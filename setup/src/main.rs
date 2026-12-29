//! Install DuffOS: a program of the system that puts the system that runs on a
//! disk, for itself or beside what is there, and puts one in order that does not
//! start any more.
//!
//! It is the window of `duffos_setup`, which knows everything about disks: what is
//! on one, what would be done to it in words, and how to do that so that a power
//! cut costs nothing. What is here asks, shows and waits.
//!
//! The pages follow one another:
//!
//! 1. Which disk.
//! 2. How: all of it, beside what is there with a size to choose, or a repair.
//! 3. The plan, a sentence for each thing that will be done, with the disk as it
//!    will be. Only now does the program ask the system for the parts of the disk
//!    that the plan writes to, and for no others ([`OpenDisk::claim`]). The system
//!    refuses every write anywhere else, whatever goes wrong here.
//! 4. If the disk is to be encrypted: the recovery key, to be written down, and on the
//!    next page typed back. The password of the disk the system asks for itself, in its
//!    own panel, when the installation is begun; it does not come by here.
//! 5. Where everything is erased, once more in a panel, with the keyboard on
//!    "Cancel".
//! 6. The installation, which can be stopped until the boot files are written.
//! 7. What came of it.
//!
//! Up to the last "yes" nothing is written, and "Cancel" ends the program. Nothing
//! is chosen beforehand that takes something from anybody, and Enter on the page
//! with the plan does nothing before the keyboard was moved to the button: whoever
//! holds the key down goes no further than there.
//!
//! The disk this system runs from, the one the computer was started from, and disks
//! Windows uses together with others are shown and cannot be chosen.
//!
//! The disks are looked at and written to on another thread, and so is the system asked for
//! the parts of one: it closes the volumes there that are open. So the window answers
//! while a slow disk makes everybody wait, and whoever sees that it is the wrong one can go back.

#![no_std]
#![no_main]

extern crate alloc;

mod computer;
mod pages;
mod people;
mod view;
mod ways;
mod work;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use drives::disks::{self, name_of};
use drives::picture::LINE;
use duffos_sdk::disk::{Disk, NotTaken, OpenDisk};
use duffos_sdk::disklock::{self, Zeroizing};
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::widgets::{Dialog, Edited, Scrollbar, TextField};
use duffos_sdk::gui::window::{Cursor, MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{Said, Word, locale, shown, t, tf, tr};
use duffos_sdk::notify::{self, Kind, Notification};
use duffos_sdk::thread::{self, JoinHandle};
use duffos_sdk::{Error, boot, println, rights, system, test_line, time};
use duffos_setup::{DiskView, Done, Entry, Failed, Left, Lock, Plan, Reason, Run, Way, Ways, Why};

use computer::{Candidate, Computer};
use pages::{AGREE, ALONG, FAT32, OTHERS, about_disk, encrypted_words, title_of};
use ways::Boxes;
use work::Running;

duffos_sdk::program! {
    main: main,
    id: "setup",
    name: "Install DuffOS",
    version: env!("CARGO_PKG_VERSION"),
    window: "640x440",
    window_min: "560x360",
    icon: "install-disk",
    single: "yes",
}

/// How long the program waits before it asks whether a disk was put in or taken out.
const LOOK_AGAIN_MS: u64 = 1500;
/// The system mostly gives the parts of a disk at once. The page only says that it takes a while
/// after so many looks, each so many milliseconds after the other.
const LOOKS: u32 = 10;
const LOOK_MS: u64 = 10;

/// Which page the window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    /// The disks are being looked at.
    Looking,
    Where,
    How,
    Ready,
    /// The recovery key of a disk that is to be encrypted.
    Key,
    /// The same key, as it was written down.
    KeyBack,
    Working,
    End,
}

/// What can be pressed, or has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    /// The disks, or the choices of what to do with one.
    List,
    /// How much of the free room DuffOS gets.
    Size,
    /// Another piece of free room.
    Place,
    /// The plan.
    Words,
    /// The box about files and settings, and the one about those of the other users.
    Along,
    Others,
    /// The box about the file system, and the one about the encryption.
    Fat32,
    Encrypted,
    /// The box about what is erased.
    Agree,
    /// Where the recovery key is typed.
    Typed,
    /// A button at the lower right, by its number from the left. The first goes on,
    /// the last ends the program.
    Button(usize),
}

/// The page with the plan.
struct Ready {
    way: Way,
    plan: Result<Plan, Reason>,
    /// The disk with the claims for exactly what the plan writes, and what those are.
    disk: Option<OpenDisk>,
    held: Vec<Run>,
    /// The thread that asks the system for them.
    asking: Option<JoinHandle<Result<OpenDisk, NotTaken>>>,
    /// Why the system did not give them.
    trouble: Option<NotTaken>,
    agreed: bool,
}

/// What came of it.
enum Outcome {
    Done(Done),
    Failed(Failed),
    /// It could not even be begun.
    NotBegun(Error),
}

struct App {
    window: Rc<Window>,
    /// The system runs from memory. Nobody has worked with it for long, so what is on
    /// it is not taken along unless the person wants that.
    is_live: bool,
    page: Page,
    looking: Option<JoinHandle<Computer>>,
    computer: Option<Computer>,
    /// The disk that is chosen, by its place in the list.
    disk: usize,
    ways: Option<Ways>,
    boxes: Boxes,
    ready: Option<Ready>,
    /// The thread that gives back what was claimed for a plan that nobody wants any more.
    leaving: Option<JoinHandle<()>>,
    /// The recovery key of the disk, as it is shown, and what was typed of it afterwards.
    key: Option<Zeroizing<String>>,
    typed: TextField,
    /// What is wrong with what was typed.
    wrong: Option<String>,
    running: Option<Running>,
    /// What is being done, or was, is a repair.
    is_repair: bool,
    /// The disk is being encrypted, or was.
    is_encrypted: bool,
    outcome: Option<Outcome>,
    /// Somebody wants to close the window while the disk is written to.
    was_warned: bool,
    focus: Stop,
    hovered: Option<(Stop, usize)>,
    pressed: Option<Stop>,
    /// The page on which the last click was that is not one of a quick series.
    clicked: Page,
    /// How much of what a page scrolls is above what is in view: disks, pixels of the
    /// choices, or lines of the plan.
    scrolled: usize,
    scrollbar: Scrollbar,
    /// The window is in front, and the number of the notice that says what came of an
    /// installation to somebody who works elsewhere.
    in_front: bool,
    told: Option<u32>,
}

/// How a box shows in the lines for the test scenarios.
fn mark(ticked: bool) -> char {
    if ticked { 'x' } else { ' ' }
}

/// The field that the recovery key is typed into. Whoever reads it off a piece of paper sees
/// what he types, and it is wiped afterwards.
fn field_for_the_key() -> TextField {
    TextField::new("").masked(true).readable()
}

impl App {
    fn bounds(&self) -> Rect {
        let (width, height) = self.window.size();
        Rect::new(0, 0, width as i32, height as i32)
    }

    fn chosen(&self) -> Option<&Candidate> {
        self.computer.as_ref()?.disks.get(self.disk)
    }

    fn view(&self) -> Option<&DiskView> {
        self.chosen()?.view.as_ref().ok()
    }

    // --- Going from page to page ----------------------------------------------------

    /// Looks at the disks, on a thread of its own.
    fn look(&mut self) {
        self.page = Page::Looking;
        self.focus = Stop::Button(1);
        self.leave_plan();
        (self.ways, self.outcome) = (None, None);
        self.was_warned = false;
        let poster = self.window.poster();
        let looking = thread::spawn("looking at the disks", move || {
            let computer = Computer::look();
            // The window hears of it when this thread is as good as over, and looks by
            // itself now and then.
            let _ = poster.post(0);
            computer
        });
        match looking {
            Ok(thread) => self.looking = Some(thread),
            // Then the window waits with everybody else.
            Err(_) => self.show_disks(Computer::look()),
        }
    }

    /// The first page: the disks, with the one chosen that was chosen before.
    fn show_disks(&mut self, computer: Computer) {
        let before = self.chosen().map(|candidate| candidate.disk.number);
        let again = |candidate: &Candidate| Some(candidate.disk.number) == before && candidate.refused().is_none();
        self.disk = computer.disks.iter().position(again).unwrap_or(0);
        self.computer = Some(computer);
        self.go_to_disks();
    }

    fn go_to_disks(&mut self) {
        self.page = Page::Where;
        self.ways = None;
        self.focus = Stop::List;
        self.scrolled = 0;
        self.keep_disk_in_view();
        if let Some(computer) = &self.computer {
            let disks: Vec<String> =
                computer.disks.iter().map(|disk| format!("{}: {}", name_of(&disk.disk), about_disk(disk))).collect();
            test_line!("setup", "disks: {}", if disks.is_empty() { "none".into() } else { disks.join(" | ") });
        }
    }

    /// The second page: what can be done with the chosen disk.
    fn show_ways(&mut self) {
        let (Some(computer), Some(view)) = (&self.computer, self.view()) else {
            return;
        };
        let ways = ways::of(computer, view, &computer.others(self.disk));
        self.ways = Some(ways);
        self.go_to_ways();
    }

    fn go_to_ways(&mut self) {
        self.leave_plan();
        self.forget_key();
        self.page = Page::How;
        self.focus = Stop::List;
        self.scrolled = 0;
        self.keep_choice_in_view();
        let (Some(ways), Some(view)) = (&self.ways, self.view()) else {
            return;
        };
        let told = ways.choices().iter().map(|choice| match &choice.refused {
            None => title_of(choice.what, view, ways.repairs()),
            Some(why) => format!("({}) {}", title_of(choice.what, view, ways.repairs()), shown(why)),
        });
        test_line!("setup", "ways: {}", told.collect::<Vec<_>>().join(" | "));
        self.tell_choice();
    }

    fn tell_choice(&self) {
        let Some(ways) = &self.ways else {
            return;
        };
        let chosen = match ways.way() {
            None => String::from("nothing"),
            Some(Way::Erase) => String::from("the whole disk"),
            Some(Way::Beside(run)) => format!("beside, {} from sector {} on", locale().size(run.bytes()), run.first),
            Some(Way::Repair(number)) => format!("a repair of partition {number}"),
            Some(Way::Bring(number)) => format!("a repair of partition {number} that brings this version"),
        };
        test_line!("setup", "chosen: {chosen}");
    }

    /// The third page: the plan for what was chosen, and the claims for it.
    fn show_plan(&mut self) {
        let Some(way) = self.ways.as_ref().and_then(Ways::way) else {
            return;
        };
        self.page = Page::Ready;
        self.focus = Stop::Words;
        self.make_plan(way);
    }

    /// Makes the plan, and asks the system for what it writes to. That happens before
    /// the person is asked, so that nobody agrees to something that cannot be done,
    /// and nobody else gets in between.
    fn make_plan(&mut self, way: Way) {
        let agreed = self.ready.as_ref().is_some_and(|before| before.agreed);
        let (Some(computer), Some(view), Some(candidate)) = (&self.computer, self.view(), self.chosen()) else {
            return;
        };
        let plan = ways::planned(computer, view, &computer.others(self.disk), way, self.boxes);
        let writes = plan.as_ref().map(Plan::writes).unwrap_or_default();
        let mut ready = Ready { way, plan, disk: None, held: writes, asking: None, trouble: None, agreed };
        let is_same = |before: &mut Ready| before.held == ready.held && (before.disk.is_some() || before.asking.is_some());
        let disk = candidate.disk.clone();
        // The same parts of the disk stay claimed.
        if let Some(before) = self.ready.take_if(is_same) {
            (ready.disk, ready.asking) = (before.disk, before.asking);
        } else {
            // Those of the plan before go back first, for some may be the same.
            self.leave_plan();
            if ready.plan.is_ok() {
                self.ask_for(disk, &mut ready);
            }
        }
        self.scrolled = 0;
        self.ready = Some(ready);
        if !self.is_asking() {
            return self.tell_plan();
        }
        for _ in 0..LOOKS {
            let _ = time::sleep_ms(LOOK_MS);
            self.follow_asking();
            if !self.is_asking() {
                return;
            }
        }
        test_line!("setup", "plan: one moment");
    }

    /// Asks the system for what a plan writes to, on a thread of its own.
    fn ask_for(&mut self, disk: Disk, ready: &mut Ready) {
        let parts: Vec<(u64, u64)> = ready.held.iter().map(|run| (run.first, run.sectors)).collect();
        let (earlier, poster) = (self.leaving.take(), self.window.poster());
        let asking = thread::spawn("asking for the disk", move || {
            if let Some(earlier) = earlier {
                earlier.join();
            }
            let taken = OpenDisk::take(&disk, &parts);
            // The window hears of it when this thread is as good as over, and looks by
            // itself now and then.
            let _ = poster.post(0);
            taken
        });
        match asking {
            Ok(thread) => ready.asking = Some(thread),
            Err(error) => ready.trouble = Some(NotTaken { error, by: None }),
        }
    }

    /// Whether the system has not answered yet that was asked for the parts of the disk.
    fn is_asking(&self) -> bool {
        self.ready.as_ref().is_some_and(|ready| ready.asking.is_some())
    }

    /// Looks whether it has.
    fn follow_asking(&mut self) {
        let Some(ready) = &mut self.ready else {
            return;
        };
        let Some(asking) = ready.asking.take_if(|asking| asking.is_finished()) else {
            return;
        };
        match asking.join() {
            Ok(disk) => ready.disk = Some(disk),
            Err(why) => ready.trouble = Some(why),
        }
        self.tell_plan();
    }

    /// Nobody wants the plan any more: what was claimed for it goes back, or will. The system
    /// opens the volumes again then that it had closed. That can take as long as closing them, so
    /// it is not the window that waits for it.
    fn leave_plan(&mut self) {
        let Some(Ready { disk, asking, .. }) = self.ready.take() else {
            return;
        };
        if disk.is_none() && asking.is_none() {
            return;
        }
        let earlier = self.leaving.take();
        let leaving = thread::spawn("giving the disk back", move || {
            if let Some(earlier) = earlier {
                earlier.join();
            }
            drop(asking.map(JoinHandle::join));
            drop(disk);
        });
        // Without another thread it has gone back by now.
        self.leaving = leaving.ok();
    }

    /// The lines for the test scenarios.
    fn tell_plan(&self) {
        let Some(ready) = &self.ready else {
            return;
        };
        match &ready.plan {
            Ok(plan) => {
                for words in plan.in_words() {
                    test_line!("setup", "plan: {}", shown(&words));
                }
                if let Some(trouble) = &ready.trouble {
                    test_line!("setup", "plan: refused, {}", Said::of(trouble));
                }
            }
            Err(why) => test_line!("setup", "no plan: {}", shown(why)),
        }
        let after = ready.plan.as_ref().map(Plan::after).unwrap_or_default();
        let after = after.iter().map(|stripe| {
            let new = if stripe.is_new { "new " } else { "" };
            format!("{new}{} {}", stripe.name, locale().size(stripe.run.bytes()))
        });
        test_line!("setup", "after: {}", after.collect::<Vec<_>>().join(" | "));
    }

    /// Whether the plan can be carried out as things are.
    fn can_begin(&self) -> bool {
        let is_agreed = |ready: &Ready| ready.agreed || ready.way != Way::Erase;
        self.ready.as_ref().is_some_and(|ready| ready.plan.is_ok() && ready.disk.is_some() && is_agreed(ready))
    }

    /// How many bytes are to be encrypted, if the plan says so.
    fn encrypted_bytes(&self) -> Option<u64> {
        self.ready.as_ref()?.plan.as_ref().ok()?.encrypted_bytes()
    }

    /// The plan is read, and agreed to.
    fn go_on_from_plan(&mut self) {
        if !self.can_begin() {
            return;
        }
        if self.encrypted_bytes().is_some() { self.show_key() } else { self.begin(None) }
    }

    /// The recovery key, for writing it down. It stays the same as long as it is about the same
    /// disk, for whoever goes back and forth.
    fn show_key(&mut self) {
        if self.key.is_none() {
            match disklock::new_recovery_key() {
                Ok(key) => self.key = Some(key),
                Err(error) => return self.show_end(Outcome::NotBegun(error)),
            }
        }
        self.page = Page::Key;
        // On no button: Enter may still be held down from the page before.
        self.focus = Stop::Words;
        if let Some(key) = &self.key {
            test_line!("setup", "recovery key: {}", **key);
        }
    }

    /// Asks the key back: one that nobody has written down is worse than none.
    fn ask_key_back(&mut self) {
        self.page = Page::KeyBack;
        self.typed = field_for_the_key();
        self.wrong = None;
        self.focus = Stop::Typed;
    }

    /// What was said about the key that was typed holds no longer once it is another.
    fn look_at_typed(&mut self, edited: Edited) {
        if edited == Edited::Text {
            self.wrong = None;
        }
    }

    /// The key is not needed any more, or it is about another disk now.
    fn forget_key(&mut self) {
        self.key = None;
        self.typed = field_for_the_key();
        self.wrong = None;
    }

    /// Looks at the key that was typed. If it is the one that was shown, the system asks for the
    /// password, and the installation begins.
    fn take_key(&mut self) {
        let (Some(key), Some(bytes)) = (&self.key, self.encrypted_bytes()) else {
            return;
        };
        if let Err(why) = disklock::compare(key, self.typed.secret().unwrap_or_default()) {
            test_line!("setup", "says: {why}");
            self.wrong = Some(why);
            self.focus = Stop::Typed;
            return;
        }
        self.wrong = None;
        // The page is seen behind the panel of the system.
        self.draw();
        let Some(key) = &self.key else {
            return;
        };
        let lock = match disklock::create(bytes, key) {
            Ok(made) => Lock::new(made.key, bytes, &made.area),
            // Whoever leaves the question about the password is where he was before it.
            Err(Error::Cancelled) => return,
            Err(error) => return self.show_end(Outcome::NotBegun(error)),
        };
        match lock {
            Ok(lock) => self.begin(Some(lock)),
            // The system has just made it.
            Err(_) => self.show_end(Outcome::NotBegun(Error::Corrupt)),
        }
    }

    /// Asks once more if a disk is to be erased, and begins.
    fn begin(&mut self, lock: Option<Lock>) {
        if self.ready.as_ref().is_some_and(|ready| ready.way == Way::Erase) && !self.is_sure() {
            return;
        }
        let Some(number) = self.chosen().map(|candidate| candidate.disk.number) else {
            return;
        };
        let Some(Ready { way, plan: Ok(plan), disk: Some(disk), .. }) = self.ready.take() else {
            return;
        };
        self.is_repair = way.is_repair();
        self.is_encrypted = lock.is_some();
        self.forget_key();
        self.page = Page::Working;
        self.focus = Stop::Button(0);
        // From here on the system asks before it ends this program.
        self.window.set_unsaved(true);
        match work::start(plan, self.boxes.whose(), lock, disk, number, self.window.poster()) {
            Ok(running) => self.running = Some(running),
            Err(error) => self.show_end(Outcome::NotBegun(error)),
        }
    }

    /// The last question before a disk is erased.
    fn is_sure(&mut self) -> bool {
        let Some(candidate) = self.chosen() else {
            return false;
        };
        let losses = candidate.view.as_ref().ok().and_then(DiskView::losses);
        let disk = name_of(&candidate.disk);
        let text = match &losses {
            Some(losses) => {
                let losses = shown(losses);
                tf!("{disk}: {losses}. All of it is lost. This cannot be undone.", disk = disk, losses = losses)
            }
            None => tf!("{disk}. This cannot be undone.", disk = disk),
        };
        let answers = [tr("Erase"), tr("Cancel")];
        let mut dialog = Dialog::confirm(tr("Erase this disk?"), &text, &answers).warning().careful();
        let window = self.window.clone();
        dialog.run(&window, &mut |canvas| self.paint(canvas)) == 0
    }

    /// Asks whether the installation is to be stopped. It waits for the answer.
    fn ask_to_stop(&mut self) {
        // It looks at the disk once more before it writes, which takes a moment on a slow
        // one, and that is when most people see that it is the wrong disk.
        let writes = self.running.as_ref().is_some_and(Running::wait);
        let had_something = self.view().is_some_and(|view| view.losses().is_some());
        let text = match self.is_erasing() {
            _ if !writes => t!("Nothing on the disk was changed yet."),
            true if had_something => {
                t!("What was on the disk is gone already. The computer cannot start from it until DuffOS is installed.")
            }
            true => t!("DuffOS is not on the disk yet, and the computer cannot start from it."),
            false => t!("Nothing that was on the disk is lost, and the new partition is not made."),
        };
        let answers = [tr("Stop installing"), tr("Continue")];
        let dialog = Dialog::confirm(tr("Stop the installation?"), tr(text), &answers);
        let mut dialog = dialog.warning().careful().for_closing();
        let window = self.window.clone();
        let stops = dialog.run(&window, &mut |canvas| self.paint(canvas)) == 0;
        if let Some(running) = &self.running {
            // It can have come to the boot files before it heard that it was to wait.
            // Then it is as good as finished, and is.
            if stops && running.may_stop() {
                running.stop();
            }
            running.go_on();
        }
    }

    /// Whether the installation that runs has the whole disk.
    fn is_erasing(&self) -> bool {
        self.ways.as_ref().and_then(Ways::way) == Some(Way::Erase)
    }

    fn show_end(&mut self, outcome: Outcome) {
        self.window.set_unsaved(false);
        self.running = None;
        self.page = Page::End;
        self.focus = Stop::Button(0);
        let (heading, text) = (self.heading_of(&outcome), self.words_of(&outcome).join(" "));
        test_line!("setup", "says: {heading}. {text} [{}]", self.labels_of(&outcome).join(" | "));
        self.outcome = Some(outcome);
        if !self.in_front {
            let is_done = matches!(self.outcome, Some(Outcome::Done(_)));
            let kind = if is_done { Kind::Info } else { Kind::Warning };
            self.told = notify::show(&Notification { title: heading, text: &text, kind, argument: None }).ok();
        }
    }

    fn heading_of(&self, outcome: &Outcome) -> &'static str {
        match outcome {
            Outcome::Done(_) if self.is_repair => tr("DuffOS is repaired"),
            Outcome::Done(_) => tr("DuffOS is installed"),
            Outcome::Failed(failed) if failed.why == Why::Stopped => tr("The installation was stopped"),
            Outcome::Failed(failed) if failed.left == Left::NothingNewer => tr("DuffOS is repaired, and has not become newer"),
            Outcome::Failed(_) | Outcome::NotBegun(_) if self.is_repair => tr("DuffOS was not repaired"),
            Outcome::Failed(_) | Outcome::NotBegun(_) => tr("DuffOS was not installed"),
        }
    }

    /// What there is to know about it, a paragraph each.
    fn words_of(&self, outcome: &Outcome) -> Vec<String> {
        match outcome {
            Outcome::Done(done) => {
                let mut words: Vec<String> = Vec::new();
                if let Some(version) = &done.brought {
                    words.push(tf!(
                        "The files that start it are written again, and DuffOS {version} is on the disk as well. The next start tries it.",
                        version = version
                    ));
                } else if self.is_repair {
                    words.push(match done.files {
                        0 => tr("Its files were in order. The files that start it are written again.").into(),
                        1 => tr("1 file was replaced, and the files that start it are written again.").into(),
                        count => {
                            tf!("{count} files were replaced, and the files that start it are written again.", count = count)
                        }
                    });
                }
                if matches!(done.entry, Entry::Made(_)) {
                    words.push(tr("From now on the computer starts DuffOS from this disk.").into());
                }
                if self.is_encrypted {
                    words.push(tr("It asks for the password of the disk first.").into());
                }
                if self.is_live {
                    words.push(tr("Take out the medium you started the computer from, and restart.").into());
                }
                // The first sentence says what the heading does; the others are about a
                // firmware that did not take an entry.
                words.extend(done.in_words().iter().skip(1).map(|said| shown(said).to_string()));
                words
            }
            // The heading has said the first half of it.
            Outcome::Failed(failed) if failed.why == Why::Stopped => Vec::from([shown(&failed.left).to_string()]),
            Outcome::Failed(failed) => {
                let mut words = Vec::from([shown(&failed.why).to_string(), shown(&failed.left).to_string()]);
                // The next repair would not know of it any more.
                words.extend(failed.repaired.iter().flat_map(|repaired| repaired.in_words()).map(|said| shown(&said).to_string()));
                words
            }
            Outcome::NotBegun(error) => {
                let error = shown(error);
                Vec::from([tf!("It could not be begun: {error}. Nothing on the disk was changed.", error = error)])
            }
        }
    }

    fn labels_of(&self, outcome: &Outcome) -> Vec<&'static str> {
        match outcome {
            Outcome::Done(_) => Vec::from([tr("Restart now"), tr("Later")]),
            _ => Vec::from([tr("Start again"), tr("Close")]),
        }
    }

    // --- What the person does --------------------------------------------------------

    fn choose_disk(&mut self, place: usize) {
        self.disk = place;
        self.keep_disk_in_view();
    }

    fn choose_way(&mut self, place: usize) {
        if self.ways.as_mut().is_some_and(|ways| ways.choose(place)) {
            self.keep_choice_in_view();
            self.tell_choice();
        }
    }

    /// The choice that was made is seen as a whole if there is room for it.
    fn keep_choice_in_view(&mut self) {
        let bounds = self.bounds();
        let area = self.ways_rect(bounds);
        let chosen = self.ways.as_ref().and_then(Ways::chosen);
        let Some(rect) = chosen.and_then(|chosen| self.choice_rects(bounds).get(chosen).copied()) else {
            return;
        };
        let (above, below) = (rect.y - area.y, rect.bottom() - area.bottom());
        self.scrolled = self.scrolled.saturating_add_signed(above.min(below.max(0)) as isize);
    }

    /// Moves what the page scrolls by so many lines or disks.
    fn scroll(&mut self, by: i32) {
        let (_, all, in_view) = self.scrolls(self.bounds());
        let by = if self.page == Page::How { by.saturating_mul(LINE) } else { by };
        self.scrolled = self.scrolled.saturating_add_signed(by as isize).min(all.saturating_sub(in_view));
    }

    fn flip(&mut self, stop: Stop) {
        match (stop, &mut self.ready) {
            (Stop::Along, Some(ready)) => {
                let way = ready.way;
                self.boxes.along = !self.boxes.along;
                test_line!("setup", "box ({}) {ALONG}", mark(self.boxes.along));
                self.make_plan(way);
            }
            (Stop::Others, Some(ready)) => {
                let way = ready.way;
                self.boxes.others = !self.boxes.others;
                test_line!("setup", "box ({}) {OTHERS}", mark(self.boxes.others));
                self.make_plan(way);
            }
            // FAT32 is for other systems, which cannot read what is encrypted: one or the other.
            (Stop::Fat32, Some(ready)) => {
                let way = ready.way;
                self.boxes.fat32 = !self.boxes.fat32;
                test_line!("setup", "box ({}) {FAT32}", mark(self.boxes.fat32));
                if self.boxes.fat32 && self.boxes.encrypted {
                    self.boxes.encrypted = false;
                    test_line!("setup", "box ( ) {}", encrypted_words(way));
                }
                self.make_plan(way);
            }
            (Stop::Encrypted, Some(ready)) => {
                let way = ready.way;
                self.boxes.encrypted = !self.boxes.encrypted;
                test_line!("setup", "box ({}) {}", mark(self.boxes.encrypted), encrypted_words(way));
                if self.boxes.encrypted && self.boxes.fat32 {
                    self.boxes.fat32 = false;
                    test_line!("setup", "box ( ) {FAT32}");
                }
                self.make_plan(way);
            }
            (Stop::Agree, Some(ready)) => {
                ready.agreed = !ready.agreed;
                test_line!("setup", "box ({}) {AGREE}", mark(ready.agreed));
            }
            _ => {}
        }
    }

    fn another_place(&mut self) {
        if let Some(ways) = &mut self.ways {
            ways.next_room();
        }
        self.tell_choice();
    }

    /// The person has pressed a button. Returns whether the program is over.
    fn press(&mut self, button: usize) -> bool {
        let is_last = button + 1 == self.buttons().len();
        match (self.page, button) {
            (Page::Looking, _) => return is_last,
            (Page::Where | Page::How | Page::Ready | Page::Key | Page::KeyBack, _) if is_last => return true,
            (Page::Where, _) => self.show_ways(),
            (Page::How, 0) => self.show_plan(),
            (Page::How, _) => self.go_to_disks(),
            (Page::Ready, 0) => self.go_on_from_plan(),
            (Page::Ready, _) => self.go_to_ways(),
            (Page::Key, 0) => self.ask_key_back(),
            (Page::Key, _) => {
                self.page = Page::Ready;
                self.focus = Stop::Words;
            }
            (Page::KeyBack, 0) => self.take_key(),
            (Page::KeyBack, _) => self.show_key(),
            (Page::Working, _) => {
                if self.running.as_ref().is_some_and(Running::may_stop) {
                    self.ask_to_stop();
                }
            }
            (Page::End, 0) => match &self.outcome {
                Some(Outcome::Done(_)) => {
                    if let Err(error) = system::restart() {
                        test_line!("setup", "no restart: {}", error.message());
                    }
                }
                _ => self.look(),
            },
            (Page::End, _) => return true,
        }
        // What had the keyboard may not be there any more. Where the recovery key is shown,
        // nothing has it at first.
        let stops = self.stops(self.bounds());
        if self.page != Page::Key
            && !stops.iter().any(|(stop, _)| *stop == self.focus)
            && let Some((first, _)) = stops.first()
        {
            self.focus = *first;
        }
        false
    }

    /// A key was pressed. Returns whether the program is over.
    fn key(&mut self, key: KeyEvent) -> bool {
        let stops = self.stops(self.bounds());
        let buttons = self.buttons();
        match (key.key, self.focus) {
            (Key::Escape, _) => {
                let last = buttons.len().saturating_sub(1);
                return buttons.get(last).is_some_and(|(_, can)| *can) && self.press(last);
            }
            (Key::Tab, focus) if !stops.is_empty() => {
                let step = if key.modifiers.shift { stops.len() - 1 } else { 1 };
                let at = stops.iter().position(|(stop, _)| *stop == focus);
                self.focus = stops[at.map_or(0, |at| (at + step) % stops.len())].0;
                if matches!(self.focus, Stop::Size | Stop::Place) {
                    self.keep_choice_in_view();
                }
            }
            (Key::Enter, Stop::Typed) => return self.press(0),
            (_, Stop::Typed) => {
                let edited = self.typed.key(&key);
                self.look_at_typed(edited);
            }
            (Key::Backspace, _) if matches!(self.page, Page::How | Page::Ready | Page::Key | Page::KeyBack) => {
                return self.press(1);
            }
            (Key::Enter | Key::Character(' '), Stop::Button(index)) => {
                return buttons.get(index).is_some_and(|(_, can)| *can) && self.press(index);
            }
            (Key::Enter | Key::Character(' '), Stop::Place) => self.another_place(),
            (Key::Character(' '), Stop::Along | Stop::Others | Stop::Fat32 | Stop::Encrypted | Stop::Agree) => self.flip(self.focus),
            // On the page with the plan Enter does nothing until the keyboard is on the
            // button: it may still be held down from the page before. The same goes for the page
            // with the recovery key, which is to be written down before anybody goes on.
            (Key::Enter, _) if !matches!(self.page, Page::Ready | Page::Key) => {
                return buttons.first().is_some_and(|(_, can)| *can) && self.press(0);
            }
            (Key::Left | Key::Right, Stop::Button(index)) => {
                let next = if key.key == Key::Left { index.checked_sub(1) } else { Some(index + 1) };
                if let Some(next) = next.filter(|next| buttons.get(*next).is_some_and(|(_, can)| *can)) {
                    self.focus = Stop::Button(next);
                }
            }
            (moves, Stop::List) => self.move_in_list(moves),
            (moves, Stop::Size) => self.move_size(moves),
            (Key::Up, Stop::Words) => self.scroll(-1),
            (Key::Down, Stop::Words) => self.scroll(1),
            (Key::PageUp, Stop::Words) => self.scroll(-6),
            (Key::PageDown, Stop::Words) => self.scroll(6),
            (Key::Home, Stop::Words) => self.scroll(i32::MIN / 2),
            (Key::End, Stop::Words) => self.scroll(i32::MAX / 2),
            _ => {}
        }
        false
    }

    fn move_in_list(&mut self, key: Key) {
        if self.page == Page::How {
            self.move_in_ways(key);
            return;
        }
        let count = self.computer.as_ref().map_or(0, |computer| computer.disks.len());
        let last = count.saturating_sub(1);
        let to = match key {
            Key::Up => self.disk.saturating_sub(1),
            Key::Down => (self.disk + 1).min(last),
            Key::Home | Key::PageUp => 0,
            Key::End | Key::PageDown => last,
            _ => return,
        };
        self.choose_disk(to);
    }

    fn move_in_ways(&mut self, key: Key) {
        let down = match key {
            Key::Up => false,
            Key::Down => true,
            Key::PageUp | Key::PageDown => return self.scroll(if key == Key::PageUp { -6 } else { 6 }),
            _ => return,
        };
        let Some(ways) = &mut self.ways else {
            return;
        };
        if ways.step(down) {
            self.keep_choice_in_view();
        } else {
            // There is nothing further that can be chosen, but maybe something to read.
            self.scroll(if down { 3 } else { -3 });
        }
        self.tell_choice();
    }

    fn move_size(&mut self, key: Key) {
        let Some(room) = self.ways.as_mut().and_then(Ways::room_mut) else {
            return;
        };
        match key {
            Key::Left | Key::Down => room.step(-1),
            Key::Right | Key::Up => room.step(1),
            Key::PageDown => room.step(-8),
            Key::PageUp => room.step(8),
            Key::Home => room.step(i32::MIN / 2),
            Key::End => room.step(i32::MAX / 2),
            _ => return,
        }
        self.tell_choice();
    }

    /// The button that chooses the size follows the mouse.
    fn drag_size(&mut self, x: i32) {
        let Some(track) = self.size_line(self.bounds()).map(|line| line.track) else {
            return;
        };
        if let Some(room) = self.ways.as_mut().and_then(Ways::room_mut) {
            room.go_to((x - track.x).max(0) as u32, track.w as u32);
        }
    }

    /// The left button of the mouse went down.
    fn mouse_down(&mut self, x: i32, y: i32, clicks: u8) {
        // Two quick clicks on "Next" mean that button. The next page can have another one
        // in the same place, "Back" or even "Install", which nobody has seen yet.
        if clicks <= 1 {
            self.clicked = self.page;
        } else if self.clicked != self.page {
            return;
        }
        if self.scrollbar.contains(x, y) {
            self.scrolled = self.scrollbar.press(x, y).unwrap_or(self.scrolled);
            return;
        }
        let Some((stop, row)) = self.at(x, y) else {
            return;
        };
        self.focus = stop;
        self.pressed = Some(stop);
        match (stop, self.page) {
            (Stop::List, Page::Where) => self.choose_disk(row),
            (Stop::List, _) => self.choose_way(row),
            (Stop::Size, _) => self.drag_size(x),
            (Stop::Along | Stop::Others | Stop::Fat32 | Stop::Encrypted | Stop::Agree, _) => self.flip(stop),
            (Stop::Typed, _) => self.typed.press(x, clicks, false),
            _ => {}
        }
    }

    /// It was let go. Returns whether the program is over.
    fn mouse_up(&mut self, x: i32, y: i32) -> bool {
        self.scrollbar.release();
        self.typed.release();
        let Some(pressed) = self.pressed.take() else {
            return false;
        };
        let is_there = self.at(x, y).is_some_and(|(stop, _)| stop == pressed);
        match pressed {
            Stop::Size => self.tell_choice(),
            Stop::Place if is_there => self.another_place(),
            Stop::Button(index) if is_there => return self.press(index),
            _ => {}
        }
        false
    }

    /// Something happened. Returns whether the program is over.
    fn handle(&mut self, event: WindowEvent) -> bool {
        match event {
            WindowEvent::Close => {
                // The system ends the program. What is half done on a disk is brought to
                // a place where it can stay, if there is time for that.
                if let Some(running) = self.running.take() {
                    running.stop();
                    let _ = running.end();
                }
                return true;
            }
            WindowEvent::CloseRequest => return self.close_request(),
            WindowEvent::Posted(_) => self.follow(),
            WindowEvent::Focus(in_front) => {
                self.in_front = in_front;
                if let Some(number) = self.told.take_if(|_| in_front) {
                    let _ = notify::withdraw(number);
                }
                return false;
            }
            WindowEvent::Resized => match self.page {
                Page::Where => self.keep_disk_in_view(),
                Page::How => self.keep_choice_in_view(),
                _ => {}
            },
            WindowEvent::Key(key) if key.pressed => {
                if self.key(key) {
                    return true;
                }
            }
            WindowEvent::MouseMove { x, y } => {
                if self.pressed == Some(Stop::Size) {
                    self.drag_size(x);
                } else if self.typed.is_selecting() {
                    self.typed.drag(x);
                } else if self.scrollbar.dragging() {
                    self.scrolled = self.scrollbar.drag(x, y).unwrap_or(self.scrolled);
                } else {
                    let over = self.at(x, y);
                    let is_text = over.is_some_and(|(stop, _)| stop == Stop::Typed);
                    self.window.set_cursor(if is_text { Cursor::Text } else { Cursor::Arrow });
                    if core::mem::replace(&mut self.hovered, over) == over {
                        return false;
                    }
                }
            }
            WindowEvent::MouseLeave => self.hovered = None,
            WindowEvent::MouseDown { x, y, button: MouseButton::Left, clicks, .. } => self.mouse_down(x, y, clicks),
            WindowEvent::MouseDown { x, y, button: MouseButton::Right, .. } => {
                if self.at(x, y).is_none_or(|(stop, _)| stop != Stop::Typed) {
                    return false;
                }
                self.focus = Stop::Typed;
                self.window.popup_menu(x, y, self.typed.menu_items());
            }
            WindowEvent::Menu(Some(id)) if self.page == Page::KeyBack => {
                let edited = self.typed.menu(id);
                self.look_at_typed(edited);
            }
            WindowEvent::MouseUp { x, y, button: MouseButton::Left } => {
                if self.mouse_up(x, y) {
                    return true;
                }
            }
            WindowEvent::Wheel { delta, .. } => self.scroll(if self.page == Page::Where { delta } else { delta * 3 }),
            _ => return false,
        }
        self.draw();
        false
    }

    /// The window is to be closed. While the disk is written to it stays, and says why.
    fn close_request(&mut self) -> bool {
        if self.page != Page::Working {
            return true;
        }
        if self.running.as_ref().is_some_and(Running::may_stop) {
            self.window.close_prompting();
            self.ask_to_stop();
        }
        self.window.close_declined();
        self.was_warned = true;
        test_line!("setup", "says: {}", tr("Do not turn the computer off."));
        self.draw();
        false
    }

    /// The other thread has something to tell.
    fn follow(&mut self) {
        if self.page == Page::Looking
            && let Some(looking) = self.looking.take_if(|looking| looking.is_finished())
        {
            self.show_disks(looking.join());
        }
        self.follow_asking();
        if self.running.as_ref().is_some_and(Running::is_over)
            && let Some(running) = self.running.take()
        {
            let outcome = match running.end() {
                Ok(done) => Outcome::Done(done),
                Err(failed) => Outcome::Failed(failed),
            };
            self.show_end(outcome);
        }
    }

    fn run(&mut self) {
        self.draw();
        // The disks belong to everybody who uses the computer, and what is on them as well: with
        // accounts nobody but an administrator may so much as read them. So he is asked before
        // there is anything to choose from, and once for everything that is done here.
        if rights::as_administrator(&Word(t!("Look at the disks, and install DuffOS on one"))) == Err(Error::Cancelled) {
            test_line!("setup", "no administrator has allowed it");
            return;
        }
        self.look();
        self.draw();
        loop {
            let event = match self.page {
                Page::Where => self.window.next_event_timeout(LOOK_AGAIN_MS),
                // The last word of the other thread comes a moment before its end.
                Page::Looking | Page::Working => self.window.next_event_timeout(200),
                _ if self.is_asking() => self.window.next_event_timeout(200),
                _ => Some(self.window.next_event()),
            };
            match event {
                Some(event) => {
                    if self.handle(event) {
                        return;
                    }
                }
                None if matches!(self.page, Page::Looking | Page::Working) || self.is_asking() => {
                    self.follow();
                    self.draw();
                }
                // A disk was put in or taken out.
                None if self.computer.as_ref().is_some_and(|computer| computer.listed != disks::all()) => {
                    self.look();
                    self.draw();
                }
                None => {}
            }
        }
    }
}

fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("{}", tr("This program shows itself in a window, and the system has given it none."));
        return 1;
    };
    let is_live = boot::info().is_ok_and(|info| info.live);
    let mut app = App {
        window,
        is_live,
        page: Page::Looking,
        looking: None,
        computer: None,
        disk: 0,
        ways: None,
        boxes: Boxes { along: !is_live, others: false, fat32: false, encrypted: false },
        ready: None,
        leaving: None,
        key: None,
        typed: field_for_the_key(),
        wrong: None,
        running: None,
        is_repair: false,
        is_encrypted: false,
        outcome: None,
        was_warned: false,
        focus: Stop::List,
        hovered: None,
        pressed: None,
        clicked: Page::Looking,
        scrolled: 0,
        scrollbar: Scrollbar::new(true),
        in_front: true,
        told: None,
    };
    app.run();
    test_line!("setup", "closed");
    0
}
