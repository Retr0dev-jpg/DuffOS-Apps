//! The page "Printers" of Settings.
//!
//! The list has the printers as every program offers them, "Save as PDF" first. The one with
//! the mark is the standard: the panel of a program that prints chooses it by itself. Below it
//! stands what the marked printer can do, and the buttons.
//!
//! A printer is added by its address. `print.app` asks the printer who it is, because it is the
//! program that reads what printers say; this page starts it, reads what is to be kept, and
//! goes on being used meanwhile. A printer behind a port that only listens cannot be asked:
//! the user says what it reads.
//!
//! One behind a USB cable is in the list by itself as long as it is plugged in, and nobody has to
//! add or remove it.
//!
//! The printers are values of the registry (`duffos_registry::printers` names them and says how
//! they are read). Nothing of them is kept anywhere else.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_sdk::Error;
use duffos_sdk::files::FsError;
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font::{self, Weight};
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Choice, Chooser, Dialog, Look};
use duffos_sdk::lang::{Plain, Say, Word, said, shown, t, tf, tr};
use duffos_sdk::print::{self, AS_PDF, Address, Colours, Language, Lookout, Order, Page as Sheet, Paper, Printer, Progress, SENDER};
use duffos_sdk::process::{self, Child, Exit};
use duffos_sdk::registry::printers::{self as stored, Printers};
use duffos_sdk::registry::system::Settings;
use duffos_sdk::registry::{self, Value};
use duffos_sdk::{rights, test_line, thread};

use crate::list::{List, Marks, ROW, Spot};
use crate::page::{self, Press, activates};
use crate::test_page;

/// The picture of the page: a printer with a sheet in it, in lines.
const ICON: &str = "tint outline 6 24 52 24 6 5, line 16 24 16 8 5, line 16 8 48 8 5, line 48 8 48 24 5, \
                    line 16 40 16 56 5, line 16 56 48 56 5, line 48 56 48 40 5, line 16 40 48 40 5";
/// Room between the list, the lines below it and the buttons.
const GAP: i32 = 10;
/// Room between two buttons.
const BUTTON_GAP: i32 = 8;
/// Height of a line of text.
const LINE: i32 = 20;
/// How often the page looks whether there is an answer.
const LOOK_MS: u64 = 150;
/// The most that is read of an answer: a few lines.
const MOST_ANSWER: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// The list of the printers.
    Printers,
    /// A row of it, under the pointer, or its scroll bar.
    Row(Spot),
    /// Looks for another printer, or gives it up.
    Add,
    Remove,
    /// The marked printer becomes the standard.
    Standard,
    Paper,
    TestPage,
}

type Place<'a> = page::Place<'a, Part>;

const BUTTONS: [Part; 5] = [Part::Add, Part::Remove, Part::Standard, Part::TestPage, Part::Paper];

/// A printer that is being looked for.
struct Search {
    address: String,
    asked: Child,
    answer: Vec<u8>,
}

pub struct PrintersPage {
    stored: Printers,
    /// Those of the list: the ones that are stored, behind the one that is a file.
    rows: Vec<Printer>,
    paper: Paper,
    list: List,
    /// Looks for printers that are plugged in or pulled out.
    lookout: Lookout,
    search: Option<Search>,
    /// What was done last, in a sentence. It stands in the place of what the marked printer can
    /// do until another is marked.
    said: String,
}

/// What a printer reads and can do: "PWG raster, colour, both sides".
fn abilities(printer: &stored::Printer) -> String {
    let mut all: Vec<&str> = Vec::new();
    all.extend(Language::from_word(&printer.language).map(Language::name));
    if printer.pdf && printer.language != Language::Pdf.word() {
        all.push(Language::Pdf.name());
    }
    all.push(if printer.colour { tr("in colour") } else { tr("in black") });
    if printer.both_sides {
        all.push(tr("on both sides"));
    }
    all.join(", ")
}

/// Whether something can be printed on a printer: one on the network is asked every time what it
/// reads, and one behind a cable was asked when it was plugged in.
fn is_of_use(printer: &stored::Printer) -> bool {
    !printer.is_usb() || !printer.language.is_empty()
}

/// How a printer is connected: "10.77.0.1, over IPP".
fn connection(address: &str) -> String {
    match Address::parse(address) {
        Ok(address) => format!("{}", shown(&address)),
        Err(_) => String::from(address),
    }
}

/// Stores the values of a printer, all or none. The printers are everybody's: `reason` is what an
/// administrator is asked for if he has to allow it.
fn store(reason: &dyn Say, values: &[(String, Value)]) -> Result<(), Error> {
    for (at, (key, value)) in values.iter().enumerate() {
        if let Err(error) = rights::with_administrator(reason, || registry::write(key, value)) {
            // The one that was not written still says what it said before.
            for (key, _) in &values[..at] {
                let _ = registry::remove(key);
            }
            return Err(error);
        }
    }
    Ok(())
}

impl PrintersPage {
    fn read_all(&mut self) -> bool {
        let stored = stored::read(&registry::list(stored::FOLDER).unwrap_or_default());
        let print::Printers { printers, paper, .. } = print::printers();
        if stored == self.stored && printers == self.rows && paper == self.paper {
            return false;
        }
        let marked = self.rows.get(self.list.cursor).map(|printer| printer.number);
        (self.stored, self.rows, self.paper) = (stored, printers, paper);
        // The mark stays with its printer, and goes to the standard when that one is gone.
        let row = self.rows.iter().position(|printer| Some(printer.number) == marked);
        if row.is_none() {
            self.said.clear();
        }
        self.list.cursor = row.unwrap_or_else(|| self.standard());
        true
    }

    /// What is stored of the marked printer; nothing if it is a file.
    fn marked(&self) -> Option<&stored::Printer> {
        self.stored.get(self.rows.get(self.list.cursor)?.number)
    }

    /// The row of the standard printer.
    fn standard(&self) -> usize {
        let number = self.stored.default.unwrap_or(AS_PDF);
        self.rows.iter().position(|printer| printer.number == number).unwrap_or(0)
    }

    // --- Layout ---------------------------------------------------------------

    fn label(&self, button: Part) -> String {
        match button {
            Part::Add if self.search.is_some() => String::from(tr("Cancel")),
            Part::Add => String::from(tr("Add a printer...")),
            Part::Remove => String::from(tr("Remove")),
            Part::Standard => String::from(tr("Use as standard")),
            Part::TestPage => String::from(tr("Print a test page")),
            _ => tf!("Paper: {paper}", paper = self.paper.name()),
        }
    }

    /// The buttons, in as many rows as they need, at the lower edge.
    fn button_rects(&self, area: Rect) -> [Rect; BUTTONS.len()] {
        // As wide as it is at its widest, so that nothing moves when it says something else.
        let wide = |button: Part| {
            let label = widgets::button_width(&self.label(button));
            if button == Part::Add { label.max(widgets::button_width(tr("Add a printer..."))) } else { label }
        };
        let (mut x, mut y) = (area.x, 0);
        let mut rects = BUTTONS.map(|button| {
            let width = wide(button);
            if x > area.x && x + width > area.right() {
                (x, y) = (area.x, y + theme::CONTROL_HEIGHT + BUTTON_GAP);
            }
            let rect = Rect::new(x, y, width, theme::CONTROL_HEIGHT);
            x = rect.right() + BUTTON_GAP;
            rect
        });
        let above = area.bottom() - theme::CONTROL_HEIGHT - y;
        for rect in &mut rects {
            rect.y += above;
        }
        rects
    }

    /// The two lines about the marked printer, or about what was done.
    fn words_rect(&self, area: Rect) -> Rect {
        let buttons = self.button_rects(area)[0].y;
        Rect::new(area.x, buttons - GAP - 2 * LINE, area.w, 2 * LINE)
    }

    fn list_rect(&self, area: Rect) -> Rect {
        let rows = ((self.words_rect(area).y - GAP - area.y - 2) / ROW).max(1);
        Rect::new(area.x, area.y, area.w, List::height_of(rows as usize))
    }

    fn words(&self) -> String {
        if let Some(search) = &self.search {
            return tf!("Looking for a printer at {address}...", address = search.address);
        }
        if !self.said.is_empty() {
            return self.said.clone();
        }
        match self.marked() {
            Some(printer) if !is_of_use(printer) => {
                tf!("{name} reads no language that DuffOS knows, as far as it says.", name = printer.name)
            }
            Some(printer) => tf!("{name}: {abilities}.", name = printer.name, abilities = abilities(printer)),
            // (One that is known, and not plugged in, is a printer too.)
            None if self.rows.len() == 1 && self.stored.printers.is_empty() => {
                String::from(tr("There is no printer yet. Plug one in, or add one by its address on the network."))
            }
            None => String::from(tr("The pages go into a file. This needs no printer.")),
        }
    }

    /// Takes the keyboard away from a button that is of no use any more, to the list.
    fn leave_button(&self, place: &mut Place<'_>) {
        if place.focus().is_some_and(|part| BUTTONS.contains(&part) && !self.can(part)) {
            place.focus_on(Part::Printers);
        }
    }

    // --- What can be done -------------------------------------------------------

    fn can(&self, button: Part) -> bool {
        match button {
            Part::Add => self.search.is_some() || self.stored.free_number().is_some(),
            // One that is plugged in would be back at once.
            Part::Remove => self.marked().is_some_and(|printer| !printer.is_usb()),
            Part::TestPage => self.marked().is_some_and(is_of_use),
            Part::Standard => match self.marked() {
                Some(printer) => self.stored.default != Some(printer.number) && is_of_use(printer),
                // The standard may be one that is not plugged in.
                None => self.stored.default.is_some(),
            },
            _ => true,
        }
    }

    /// Says that something could not be kept, unless it is the user who has not allowed it.
    fn not_kept(&mut self, place: &mut Place<'_>, error: Error) {
        if error == Error::Cancelled {
            test_line!("settings", "no administrator has allowed it");
            return;
        }
        test_line!("settings", "not kept: {error}");
        let text = tf!("The settings could not be saved: {why}.", why = shown(&error));
        place.tell(self, Dialog::message(tr("Printers"), &text).warning());
    }

    /// Draws the page as it is without the panel that has just been answered: the system may
    /// ask something over it now.
    fn show_page(&mut self, place: &mut Place<'_>) {
        place.redraw();
        place.draw(self);
    }

    /// Asks for an address, and begins to look which printer is there.
    fn add(&mut self, place: &mut Place<'_>, address: &str) {
        let text = tr("Where is the printer? Its own menu or its label says the address: 192.168.1.20, or a name.");
        let mut dialog = Dialog::prompt(tr("Add a printer"), text, address, tr("Look for it"));
        if place.ask(self, |window, behind| dialog.run(window, behind)) != 0 {
            return;
        }
        let address = dialog.value().trim().to_string();
        if address.is_empty() {
            return;
        }
        match process::spawn(SENDER, &["--ask", &address], true) {
            Ok(asked) => {
                test_line!("settings", "looking for a printer at {address}");
                self.search = Some(Search { address, asked, answer: Vec::new() });
                self.said.clear();
            }
            Err(error) => {
                let why = process::describe(error);
                let text = tf!("The program that speaks to the printers could not be started: {why}.", why = why);
                place.tell(self, Dialog::message(tr("Add a printer"), &text).warning());
            }
        }
        place.redraw();
    }

    /// Reads what there is of the answer. Whether it is over.
    fn look(search: &mut Search) -> bool {
        let mut piece = [0; 512];
        loop {
            match search.asked.read_output(&mut piece, 0) {
                Ok(Some(0)) => return false,
                Ok(Some(count)) => {
                    let room = MOST_ANSWER.saturating_sub(search.answer.len());
                    search.answer.extend_from_slice(&piece[..count.min(room)]);
                }
                Ok(None) | Err(_) => return true,
            }
        }
    }

    /// The printer has answered, or nobody has.
    fn answered(&mut self, place: &mut Place<'_>, search: Search) {
        let is_there = search.asked.wait() == Ok(Exit::Exited(0));
        let answer = String::from_utf8_lossy(&search.answer);
        let (values, model) = answer.split_once("\n\n").unwrap_or((&answer, ""));
        let found = stored::read(&registry::parse_list(values)).printers.pop();
        match found {
            Some(printer) if is_there => self.offer(place, printer, model.trim()),
            _ => {
                let why = match answer.trim() {
                    "" => tr("Nobody knows why."),
                    why => why,
                };
                test_line!("settings", "no printer: {why}");
                let dialog = Dialog::confirm(tr("Add a printer"), why, &[tr("Change the address"), tr("Cancel")]).warning();
                if place.tell(self, dialog) == 0 {
                    self.add(place, &search.address);
                }
            }
        }
    }

    /// Shows which printer it is, asks for its name and keeps it.
    fn offer(&mut self, place: &mut Place<'_>, mut printer: stored::Printer, model: &str) {
        if printer.language.is_empty() {
            let languages = [Language::Pcl, Language::PostScript];
            let choices = languages.map(|language| Choice { icon: Icon::Printer, label: String::from(language.name()) });
            let text = tr("This printer cannot be asked what it reads. Its manual says so; most laser printers read PCL.");
            let Some(chosen) = place.choose(self, Chooser::new(tr("Add a printer"), text, choices.to_vec())) else {
                return;
            };
            printer.language = String::from(languages[chosen].word());
            // What is written in PCL is black.
            printer.colour = languages[chosen] == Language::PostScript;
        }
        let what = match model {
            "" => connection(&printer.address),
            model => format!("{model} ({})", connection(&printer.address)),
        };
        let text = tf!("{printer}: {abilities}. What is it to be called?", printer = what, abilities = abilities(&printer));
        let is_first = self.stored.printers.is_empty();
        let mut dialog = Dialog::prompt(tr("Add a printer"), &text, &printer.name, tr("Add")).tick(tr("Use as standard"), is_first);
        if place.ask(self, |window, behind| dialog.run(window, behind)) != 0 {
            return;
        }
        let name = dialog.value().trim().to_string();
        if !name.is_empty() {
            printer.name = name;
        }
        // Somebody else may have taken the number meanwhile.
        self.read_all();
        let Some(number) = self.stored.free_number() else { return };
        printer.number = number;
        let mut values = printer.values();
        if dialog.ticked() {
            values.push((String::from(stored::DEFAULT), Value::Number(i64::from(number))));
        }
        self.show_page(place);
        if let Err(error) = store(&said!("Add the printer {name}", name = Plain(&printer.name)), &values) {
            self.not_kept(place, error);
            return;
        }
        test_line!("settings", "added printer {number}: {} at {} ({})", printer.name, printer.address, printer.language);
        self.said = tf!("{name} was added.", name = printer.name);
        self.read_all();
        self.list.cursor = self.rows.iter().position(|row| row.number == number).unwrap_or(0);
        self.list.show_cursor();
        place.redraw();
    }

    fn remove(&mut self, place: &mut Place<'_>) {
        let Some((number, name)) = self.marked().map(|printer| (printer.number, printer.name.clone())) else { return };
        let question = tf!("Take {name} out of the list? What it is printing now goes on.", name = name);
        if place.tell(self, Dialog::confirm(tr("Remove"), &question, &[tr("Remove"), tr("Cancel")])) != 0 {
            return;
        }
        self.show_page(place);
        let mut keys = stored::keys_of(number);
        if self.stored.default == Some(number) {
            keys.push(String::from(stored::DEFAULT));
        }
        let reason = said!("Remove the printer {name}", name = Plain(&name));
        let mut outcome = Ok(());
        for key in keys {
            let removed = rights::with_administrator(&reason, || registry::remove(&key)).map(|_| ());
            let is_left = removed == Err(Error::Cancelled);
            outcome = outcome.and(removed);
            // The rest goes too, whatever became of one of them, unless nobody has allowed it.
            if is_left {
                break;
            }
        }
        self.read_all();
        if let Err(error) = outcome {
            self.not_kept(place, error);
        } else {
            test_line!("settings", "removed printer {number}: {name}");
            self.said = tf!("{name} was removed.", name = name);
        }
        place.redraw();
    }

    fn make_standard(&mut self, place: &mut Place<'_>) {
        let Some(number) = self.rows.get(self.list.cursor).map(|printer| printer.number) else { return };
        let outcome = rights::with_administrator(&Word(t!("Change the standard printer")), || match number {
            AS_PDF => registry::remove(stored::DEFAULT),
            number => registry::write(stored::DEFAULT, &Value::Number(i64::from(number))),
        });
        self.read_all();
        if let Err(error) = outcome {
            self.not_kept(place, error);
        }
        place.redraw();
    }

    fn choose_paper(&mut self, place: &mut Place<'_>) {
        let choices = Paper::ALL.map(|paper| Choice { icon: Icon::File, label: String::from(paper.name()) });
        let at = Paper::ALL.iter().position(|paper| *paper == self.paper).unwrap_or(0);
        let text = tr("Which paper is in the printers? A program that prints can choose another one.");
        let Some(chosen) = place.choose(self, Chooser::new(tr("Paper"), text, choices.to_vec()).selected(at)) else {
            return;
        };
        self.show_page(place);
        let paper = Value::Text(String::from(Paper::ALL[chosen].name()));
        let outcome =
            rights::with_administrator(&Word(t!("Change the paper in the printers")), || registry::write(stored::PAPER, &paper));
        self.read_all();
        if let Err(error) = outcome {
            self.not_kept(place, error);
        }
        place.redraw();
    }

    /// Prints a page that shows whether everything is right.
    fn print_test_page(&mut self, place: &mut Place<'_>) {
        let Some(address) = self.marked().map(|printer| connection(&printer.address)) else { return };
        let printer = self.rows[self.list.cursor].clone();
        let sheet = Sheet::new(self.paper);
        let lines = test_page::lines(&printer.name, &address, &sheet);
        let colours = if printer.colour { Colours::Rgb } else { Colours::Grey };
        let order = Order {
            document: String::from(tr("Test page")),
            file: String::new(),
            paper: self.paper,
            pages: 1..=1,
            copies: 1,
            both_sides: false,
            colour: printer.colour,
            printer,
        };
        let done = place.ask(self, |window, behind| {
            let progress = Progress::new(window, &order);
            let theirs = progress.clone();
            let work = move || {
                print::run(&order.document, &order, &theirs, &mut |job, _| {
                    job.page(colours, &mut |canvas, top| test_page::draw(&sheet, &lines, canvas, top))
                });
            };
            if thread::spawn("printing", work).is_err() {
                let why = widgets::explain(FsError::NoMemory);
                Dialog::message(tr("The document was not printed"), why).warning().run(window, behind);
                return None;
            }
            widgets::show_progress(window, behind, &progress).then(|| progress.done())
        });
        self.said = done.unwrap_or_default();
    }
}

impl page::Page for PrintersPage {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        let mut this = Self {
            stored: Printers::default(),
            rows: Vec::new(),
            paper: Paper::default(),
            list: List::new(),
            lookout: Lookout::new(),
            search: None,
            said: String::new(),
        };
        this.read_all();
        this
    }

    fn title(&self) -> &'static str {
        t!("Printers")
    }

    fn icon(&self) -> Icon {
        Icon::from_description(ICON).unwrap_or(Icon::Printer)
    }

    fn about(&self) -> &'static str {
        t!("Where the programs can print.")
    }

    fn enter(&mut self, place: &mut Place<'_>) {
        self.said.clear();
        // Whatever is plugged in is asked again who it is.
        self.lookout = Lookout::new();
        self.lookout.look();
        self.read_all();
        self.list.cursor = self.standard();
        self.list.show_cursor();
        place.redraw();
    }

    fn read(&mut self, place: &mut Place<'_>) {
        if self.read_all() {
            self.leave_button(place);
            place.redraw();
        }
    }

    fn every_ms(&self) -> Option<u64> {
        Some(if self.search.is_some() { LOOK_MS } else { Lookout::EVERY_MS })
    }

    fn tick(&mut self, place: &mut Place<'_>) -> bool {
        let is_new = self.lookout.look() && self.read_all();
        if is_new {
            self.leave_button(place);
        }
        if !self.search.as_mut().is_some_and(Self::look) {
            return is_new;
        }
        if let Some(search) = self.search.take() {
            self.answered(place, search);
        }
        true
    }

    fn stops(&self, _: &Place<'_>) -> Vec<Part> {
        let mut stops = Vec::from([Part::Printers]);
        stops.extend(BUTTONS.into_iter().filter(|&button| self.can(button)));
        stops
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        if let Some(spot) = self.list.at(x, y) {
            return Some(Part::Row(spot));
        }
        let mut buttons = BUTTONS.into_iter().zip(self.button_rects(place.area()));
        buttons.find(|(button, rect)| rect.contains(x, y) && self.can(*button)).map(|(button, _)| button)
    }

    fn arrange(&mut self, place: &mut Place<'_>) {
        self.list.arrange(self.list_rect(place.area()), self.rows.len());
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let area = place.area();
        let marks = Marks {
            focused: place.keyboard_on() == Some(Part::Printers),
            over: place.over(|part| match part {
                Part::Row(spot) => Some(spot),
                _ => None,
            }),
            chosen: Some(self.standard()),
        };
        self.list.paint(painter, &marks, |painter, row, area| {
            // The one the buttons are for shows also while the keyboard is somewhere else.
            let weight = if row == self.list.cursor { Weight::Bold } else { Weight::Regular };
            let printer = &self.rows[row];
            let note = match self.stored.get(printer.number) {
                Some(printer) => connection(&printer.address),
                None => String::from(tr("a file")),
            };
            // A name matters more than where the printer is.
            let name = font::text_width(&printer.name).min(area.w * 2 / 3);
            let room = (area.w - name - 16).max(0);
            let note_x = area.right() - font::text_width(&note).min(room);
            painter.text_fitted(area.x, text_y(area), &printer.name, note_x - 16 - area.x, theme::TEXT, weight);
            painter.text_fitted(note_x, text_y(area), &note, area.right() - note_x, theme::TEXT_MUTED, Weight::Regular);
        });

        let words = self.words_rect(area);
        for (at, line) in widgets::wrap(&self.words(), (words.w / font::CELL_W as i32) as usize).iter().take(2).enumerate() {
            painter.text(words.x, words.y + at as i32 * LINE, line, theme::TEXT_MUTED);
        }
        for (button, rect) in BUTTONS.into_iter().zip(self.button_rects(area)) {
            widgets::button(painter, rect, &self.label(button), Look::Plain, place.touch(button).disabled(!self.can(button)));
        }
    }

    fn told(&self, place: &Place<'_>) -> String {
        let names: Vec<&str> = self.rows.iter().map(|printer| printer.name.as_str()).collect();
        format!(
            "Printers: {}; standard {}, marked {}, paper {}, keyboard on {}; {}",
            names.join(" | "),
            names[self.standard()],
            names.get(self.list.cursor).unwrap_or(&"nothing"),
            self.paper.name(),
            place.keyboard_told(),
            self.words(),
        )
    }

    fn is_button(&self, part: Part) -> bool {
        BUTTONS.contains(&part)
    }

    fn act(&mut self, place: &mut Place<'_>, part: Part) {
        self.list.cursor = self.list.cursor.min(self.rows.len() - 1);
        match part {
            Part::Add => match self.search.take() {
                Some(search) => {
                    // What it says now nobody wants to know.
                    let _ = search.asked.kill();
                    test_line!("settings", "no longer looking");
                    place.redraw();
                }
                None if self.can(part) => self.add(place, ""),
                None => {}
            },
            Part::Remove if self.can(part) => self.remove(place),
            Part::Standard | Part::Printers if self.can(Part::Standard) => self.make_standard(place),
            Part::TestPage if self.can(part) => self.print_test_page(place),
            Part::Paper => self.choose_paper(place),
            _ => {}
        }
        self.leave_button(place);
    }

    fn key(&mut self, place: &mut Place<'_>, part: Part, key: KeyEvent) {
        match part {
            Part::Printers if self.list.key(&key) => {
                self.said.clear();
                place.redraw();
            }
            Part::Printers if key.key == Key::Delete => self.act(place, Part::Remove),
            _ if activates(&key) => self.act(place, part),
            _ => {}
        }
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, press: Press) {
        match part {
            Part::Row(Spot::Row(row)) => {
                place.focus_on(Part::Printers);
                self.list.cursor = row;
                self.said.clear();
            }
            Part::Row(Spot::Bar) => self.list.press_bar(press.x, press.y),
            _ => place.focus_on(part),
        }
    }

    fn drag(&mut self, place: &mut Place<'_>, x: i32, y: i32) -> bool {
        let moves = self.list.drag(x, y);
        if moves {
            place.redraw();
        }
        moves
    }

    fn release(&mut self) {
        self.list.release();
    }

    fn wheel(&mut self, place: &mut Place<'_>, x: i32, y: i32, rows: isize) {
        if self.list.wheel(x, y, rows) {
            place.redraw();
        }
    }
}
