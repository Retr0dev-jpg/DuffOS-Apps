//! "Computer": the disks of the computer, where a window shows a folder
//! otherwise.
//!
//! Each volume that people have files on is a card: a picture, its name, a bar
//! that shows how full it is, and the room that is left. One that has no files
//! to show says why in the place of the bar. The ones that stay in the computer
//! come first, and those that can be taken out have a heading of their own. A
//! click opens a disk, which may have to be put in order first; from its menu it
//! is closed, so that it can be taken out, and looked at for damage.
//!
//! What a disk has to do can take its time. The window asks for it in a thread,
//! says in the status bar what is going on, and can be used meanwhile.

use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use duffos_explorer::cards::{Cards, Measures, Way};
use duffos_explorer::ops::{self, Halt};
use duffos_explorer::{several, words};
use duffos_sdk::files::{self as fs, FsError, Metadata, path};
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font::{self, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::menu::MenuItem;
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Dialog};
use duffos_sdk::lang::{self, Plain, Said, said, tf, tr};
use duffos_sdk::volumes::{self, Asked, Content, Volume};
use duffos_sdk::{Error, rights, test_line, time};
use files::{Asking, act};

use super::{CHECK, COMPUTER, Drag, EJECT, HUGE, Layout, OPEN, PROPERTIES, SMALL, Target, View};

/// How large a card is, at least, and the room between two of them.
const CARD_W: i32 = 264;
const CARD_H: i32 = 70;
/// Room between two cards, and at both sides of them. There is little: two
/// stand side by side in a window as it opens.
const CARD_GAP: i32 = 4;
const MARGIN: i32 = 3;
/// Room from the top of a heading to the cards below it, and above it.
const HEADING: i32 = 30;
const ABOVE: i32 = 10;
/// Height of the bar that shows how full a disk is.
const BAR: i32 = 12;
/// Room at both ends of a card, and beside its picture. The headings begin
/// where the pictures do.
const INSET: i32 = 8;
/// Height of a line of a card.
const LINE: i32 = 18;
/// Side of the picture that a disk is closed with, so that it can be taken out.
const EJECT_SIDE: i32 = icons::LARGE as i32;
/// How long the pointer rests on it before it says what it does, and how high
/// the panel is that says it.
const HINT_MS: u64 = 400;
const HINT_H: i32 = 30;
/// How far the wheel, and something that is carried at the edge, moves the
/// cards for each row that it would move a list by.
const SCROLL_STEP: isize = 20;
/// The window waits so long for an answer about the disks before it goes on
/// without one.
const AT_ONCE_MS: u64 = 150;
/// What a thread posts when it is done. Who has sent it knows what it was about.
const ANSWERED: u64 = 1;

/// The disks as the system listed them the last time, or why it did not: the
/// list of the window is made of them ([`super::Shown`]).
pub(super) type Found = Rc<RefCell<Result<Vec<Volume>, FsError>>>;

/// What the window knows about the disks of the computer, and what it waits for.
pub(super) struct Disks {
    pub(super) found: Found,
    /// A thread that asks which there are, and whether it is to ask again.
    asked: Option<Asked<Result<Vec<Volume>, FsError>>>,
    again: bool,
    /// The disk to select once the answer is there.
    wanted: Option<String>,
    /// The disk that the status bar says is gone, and the words for it. They
    /// do not stay longer than they are true.
    gone: Option<(String, String)>,
    /// What the status bar says has to wait for a check: that too only as long
    /// as it is so.
    held_up: Option<String>,
    work: Option<Work>,
    /// The disk that is looked at for damage while the user does something
    /// else.
    checked: Option<Volume>,
    /// How far the cards are scrolled, in pixels.
    pub(super) top: i32,
    /// The pointer rests on the picture that closes a disk.
    resting: Option<Resting>,
}

struct Resting {
    /// The number of the card.
    index: usize,
    since: u64,
    /// It has rested long enough to be told what the picture is for.
    is_told: bool,
}

/// What a disk is doing.
struct Work {
    disk: Volume,
    kind: Kind,
    asked: Asked<Result<(), FsError>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// It is opened, to be shown.
    Open,
    /// It is opened, to be looked at for damage.
    OpenToCheck,
    /// It is closed, to be taken out.
    Eject,
}

impl Disks {
    pub(super) fn new() -> Self {
        Self {
            found: Rc::new(RefCell::new(Ok(Vec::new()))),
            asked: None,
            again: false,
            wanted: None,
            gone: None,
            held_up: None,
            work: None,
            checked: None,
            top: 0,
            resting: None,
        }
    }

    /// Whether the window has something to say in a moment.
    pub(super) fn is_waiting(&self) -> bool {
        self.resting.as_ref().is_some_and(|resting| !resting.is_told)
    }

    /// Whether the window does not know of any disk yet.
    pub(super) fn is_looking(&self) -> bool {
        self.asked.is_some() && self.found.borrow().as_ref().is_ok_and(Vec::is_empty)
    }

    /// The words that said that a disk is gone, once it is there again.
    fn no_longer_gone(&mut self) -> Option<String> {
        // A list that was asked for before the disk went still has it.
        let is_back = self.gone.as_ref().is_some_and(|(name, _)| !self.again && self.called(name).is_some());
        if is_back { self.gone.take().map(|(_, words)| words) } else { None }
    }

    /// The disk with this name in the list of the window.
    pub(super) fn called(&self, name: &str) -> Option<Volume> {
        self.found.borrow().as_ref().ok()?.iter().find(|disk| disk.title() == name).cloned()
    }
}

/// The disks as the entries of a list.
pub(super) fn entries(found: &Found) -> Result<Vec<Metadata>, FsError> {
    let entry = |disk: &Volume| Metadata { name: disk.title().into(), is_dir: true, size: 0, modified: None };
    found.borrow().as_ref().map(|disks| disks.iter().map(entry).collect()).map_err(|&error| error)
}

/// How much room is left on a disk, in words: "81.8 MB free of 95.9 MB".
fn room_of(disk: &Volume) -> Said {
    said!("{free} free of {total}", free = words::Size(disk.free_bytes), total = words::Size(disk.total_bytes))
}

/// The line below the name of a disk: why it is of no use, or its room.
pub(super) fn about(disk: &Volume) -> Said {
    disk.remark().unwrap_or_else(|| room_of(disk))
}

/// Whether the card of a disk has a bar: as much of it filled as of the disk,
/// or how far a check of it is. Others have only the reason why they have none.
fn has_bar(disk: &Volume) -> bool {
    disk.progress.is_some() || (disk.remark().is_none() && disk.total_bytes > 0)
}

/// The reason, in lines as long as a card has room for.
fn reason(disk: &Volume, room: i32) -> Vec<String> {
    widgets::wrap(&shown(&about(disk)), (room / font::CELL_W as i32).max(0) as usize)
}

/// Where the words begin on a card, and how much room there is for them.
fn words_of(card: Rect) -> (i32, i32) {
    let x = card.x + INSET + HUGE + INSET;
    (x, (card.right() - INSET - x).max(0))
}

/// Where the name stands on the card of a disk: what is below it is in the
/// middle of the card together with it.
fn name_top(disk: &Volume, card: Rect) -> i32 {
    let lines = if has_bar(disk) { BAR + 3 + 4 + LINE } else { 2 + reason(disk, words_of(card).1).len() as i32 * LINE };
    card.y + (card.h - LINE - lines) / 2
}

fn shown(said: &Said) -> String {
    lang::shown(said).to_string()
}

impl View {
    /// The disk that an entry of the list stands for.
    pub(super) fn disk_at(&self, index: usize) -> Option<Volume> {
        self.disks.called(&self.model.entries().get(index)?.name)
    }

    /// The disk that is selected.
    pub(super) fn chosen_disk(&self) -> Option<Volume> {
        self.disk_at(self.model.selected()?)
    }

    // --- Where the cards are ----------------------------------------------

    /// The places of the cards, before anything is scrolled.
    fn cards(&self, layout: &Layout) -> Cards {
        let disks: Vec<Option<Volume>> = (0..self.model.entries().len()).map(|index| self.disk_at(index)).collect();
        let removable = disks.iter().flatten().filter(|disk| disk.can_be_taken_out()).count();
        // Wide enough for the longest line below a bar.
        let below_a_bar = disks.iter().flatten().filter(|disk| has_bar(disk));
        let words = below_a_bar.map(|disk| font::text_width(&shown(&about(disk)))).max().unwrap_or(0);
        Cards::new(
            &[disks.len() - removable, removable],
            Measures {
                room: layout.right - layout.list.x,
                width: CARD_W.max(INSET + HUGE + INSET + words + INSET),
                height: CARD_H,
                gap: CARD_GAP,
                margin: MARGIN,
                heading: HEADING,
                above: ABOVE,
            },
        )
    }

    /// Where the card of a disk is in the window.
    fn card_rect(&self, layout: &Layout, cards: &Cards, index: usize) -> Rect {
        cards.places().get(index).map_or(Rect::new(0, 0, 0, 0), |place| {
            Rect::new(layout.list.x + place.x, layout.list.y + place.y - self.disks.top, cards.width(), CARD_H)
        })
    }

    /// Where the menu opens that a key asks for: at the card that is selected.
    pub(super) fn disk_menu_place(&self, layout: &Layout, index: usize) -> (i32, i32) {
        let card = self.card_rect(layout, &self.cards(layout), index);
        (words_of(card).0, card.bottom() - 4)
    }

    /// The part of a card that closes the disk so that it can be taken out:
    /// behind the name.
    fn eject_rect(disk: &Volume, card: Rect) -> Rect {
        Rect::new(card.right() - INSET - EJECT_SIDE + 2, name_top(disk, card) - 1, EJECT_SIDE, EJECT_SIDE)
    }

    /// What is at this point of the list.
    pub(super) fn disk_target(&self, layout: &Layout, x: i32, y: i32) -> Target {
        let cards = self.cards(layout);
        match cards.at(x - layout.list.x, y - layout.list.y + self.disks.top) {
            None => Target::List,
            Some(index) => {
                let card = self.card_rect(layout, &cards, index);
                let closes = self
                    .disk_at(index)
                    .is_some_and(|disk| disk.can_be_taken_out() && Self::eject_rect(&disk, card).contains(x, y));
                if closes { Target::Eject(index) } else { Target::Row(index) }
            }
        }
    }

    /// Tells the scroll bar how high the cards are together, and keeps them
    /// where they can be scrolled to.
    pub(super) fn arrange_disks(&mut self, layout: &Layout) {
        let cards = self.cards(layout);
        self.disks.top = self.disks.top.clamp(0, cards.last_top(layout.list.h));
        self.scrollbar.set(
            layout.scrollbar,
            cards.height() as usize,
            layout.list.h.max(1) as usize,
            self.disks.top as usize,
        );
    }

    /// Moves the cards by so many rows of a list. Returns whether they moved.
    pub(super) fn scroll_disks(&mut self, rows: isize) -> bool {
        let layout = self.layout();
        let last = self.cards(&layout).last_top(layout.list.h);
        let top = self.disks.top.saturating_add((rows * SCROLL_STEP) as i32).clamp(0, last);
        core::mem::replace(&mut self.disks.top, top) != top
    }

    /// Brings the card that is selected into view.
    fn show_chosen_disk(&mut self) {
        if let Some(index) = self.model.selected() {
            let layout = self.layout();
            self.disks.top = self.cards(&layout).scrolled_to(index, self.disks.top, layout.list.h);
        }
    }

    /// An arrow key among the disks: selects the card it leads to.
    pub(super) fn step_disks(&mut self, way: Way) {
        let last = self.model.entries().len().checked_sub(1);
        let to = match self.model.selected() {
            Some(from) => Some(self.cards(&self.layout()).step(from, way)),
            None if matches!(way, Way::Up | Way::Left) => last,
            None => last.map(|_| 0),
        };
        self.choose_disk(to);
    }

    pub(super) fn choose_disk(&mut self, index: Option<usize>) {
        self.model.select(index);
        self.show_chosen_disk();
    }

    // --- Drawing ------------------------------------------------------------

    pub(super) fn paint_disks(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        let left = layout.list.x + MARGIN + INSET;
        let right = layout.right - MARGIN - INSET;
        let cards = self.cards(layout);
        for heading in cards.headings() {
            // The words, and a line from them to the right.
            let area = Rect::new(left, layout.list.y + heading.top - self.disks.top, (right - left).max(0), 20);
            let words = if heading.group == 0 { tr("Disks") } else { tr("Removable disks") };
            let after = painter.bold(left, text_y(area), words, theme::TEXT);
            painter.fill(Rect::new(after + 10, area.y + area.h / 2, (right - after - 10).max(0), 1), theme::DIVIDER);
        }
        for index in 0..self.model.entries().len() {
            let area = self.card_rect(layout, &cards, index);
            if let Some(disk) = self.disk_at(index)
                && area.bottom() > layout.list.y
                && area.y < layout.list.bottom()
            {
                self.paint_disk(painter, &disk, index, area);
            }
        }
        if self.model.entries().is_empty() {
            let words = match self.model.error() {
                Some(error) => tf!("The disks cannot be shown. {why}", why = widgets::explain(error)),
                None if self.model.search().is_empty() => String::from(tr("Looking at the disks...")),
                None => tf!("No disk has \"{words}\" in its name.", words = self.model.search()),
            };
            painter.text(left, layout.list.y + ABOVE + 4, &words, theme::TEXT_MUTED);
        }
        self.scrollbar.paint(painter, self.hover == Target::Scrollbar);
    }

    fn paint_disk(&self, painter: &mut Painter<'_, '_>, disk: &Volume, index: usize, area: Rect) {
        let active = self.focused && !self.search.is_focused();
        let touched = [Target::Row(index), Target::Eject(index)].contains(&self.hover);
        let below = if self.takes() == Some(Target::Row(index)) {
            // What is carried would go onto this disk.
            painter.panel(area, theme::RADIUS_CONTROL, theme::SELECTION, theme::ACCENT_MARK);
            theme::SELECTION
        } else if self.model.is_chosen(index) {
            let color = if active { theme::SELECTION } else { theme::HOVER_CHROME };
            painter.round(area, theme::RADIUS_CONTROL, color);
            color
        } else if touched {
            painter.round(area, theme::RADIUS_CONTROL, theme::HOVER);
            theme::HOVER
        } else {
            theme::SURFACE
        };
        let picture = if disk.can_be_taken_out() { Icon::Stick } else { Icon::Disk };
        let (x, y) = (area.x + INSET, area.y + (area.h - HUGE) / 2);
        painter.icon(picture, icons::HUGE, x, y, theme::TEXT);
        if disk.needs_password() {
            // A small padlock, with some room around it, at the lower right.
            let around = Rect::new(x + HUGE - SMALL, y + HUGE - SMALL, SMALL + 4, SMALL + 4);
            painter.round(around, theme::RADIUS_CONTROL, below);
            painter.icon(Icon::Lock, icons::SMALL, around.x + 2, around.y + 2, theme::TEXT);
        }

        let (x, room) = words_of(area);
        let name = Rect::new(x, name_top(disk, area), room, LINE);
        let for_name = if disk.can_be_taken_out() { room - EJECT_SIDE } else { room };
        painter.text_fitted(x, text_y(name), disk.title(), for_name.max(0), theme::TEXT, Weight::Regular);
        if has_bar(disk) {
            let bar = Rect::new(x, name.bottom() + 3, room, BAR);
            painter.fill(bar, theme::BORDER);
            let inside = bar.inset(1);
            painter.fill(inside, theme::CHROME_INACTIVE);
            let (filled, color) = filled(disk, inside.w);
            painter.fill(Rect::new(inside.x, inside.y, filled, inside.h), color);
            let line = Rect::new(x, bar.bottom() + 4, room, LINE);
            painter.text_fitted(x, text_y(line), &shown(&about(disk)), room, theme::TEXT_MUTED, Weight::Regular);
        } else {
            for (number, words) in reason(disk, room).iter().enumerate() {
                let line = Rect::new(x, name.bottom() + 2 + number as i32 * LINE, room, LINE);
                painter.text(x, text_y(line), words, theme::TEXT_MUTED);
            }
        }

        if disk.can_be_taken_out() {
            let target = Target::Eject(index);
            let side = Self::eject_rect(disk, area);
            if self.hover == target {
                let held = self.drag == Drag::Button(target);
                painter.round(side, theme::RADIUS_CONTROL, if held { theme::PRESSED } else { theme::HOVER_CHROME });
            }
            let color = if self.hover == target { theme::TEXT } else { theme::TEXT_MUTED };
            let inset = (EJECT_SIDE - SMALL) / 2;
            painter.icon(Icon::Eject, icons::SMALL, side.x + inset, side.y + inset, color);
        }
    }

    /// Says what the picture is for that the pointer rests on, below it.
    pub(super) fn paint_disk_hint(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        let Some(resting) = self.disks.resting.as_ref().filter(|resting| resting.is_told) else {
            return;
        };
        let Some(disk) = self.disk_at(resting.index) else { return };
        let side = Self::eject_rect(&disk, self.card_rect(layout, &self.cards(layout), resting.index));
        let words = tr("Safely remove");
        let width = font::text_width(words) + 2 * 12;
        let x = (side.x + (side.w - width) / 2).min(layout.right - width - 4).max(layout.list.x + 4);
        let below = side.bottom() + 6;
        let y = if below + HINT_H <= layout.list.bottom() { below } else { side.y - 6 - HINT_H };
        let hint = Rect::new(x, y, width, HINT_H);
        painter.shadow(hint, theme::RADIUS_CONTROL, theme::SHADOW_PLAIN);
        painter.panel(hint, theme::RADIUS_CONTROL, theme::SURFACE, theme::BORDER);
        painter.text(hint.x + 12, text_y(hint), words, theme::TEXT);
    }

    /// Follows whether the pointer rests on the picture that closes a disk.
    pub(super) fn follow_disk_hint(&mut self) {
        let on = match self.hover {
            Target::Eject(index) if self.drag == Drag::Nothing => Some(index),
            _ => None,
        };
        let now = time::uptime_ms();
        match &mut self.disks.resting {
            Some(resting) if on == Some(resting.index) => {
                if !resting.is_told && now.saturating_sub(resting.since) >= HINT_MS {
                    resting.is_told = true;
                    self.stale = true;
                    test_line!("explorer", "hint: Safely remove");
                }
            }
            resting => {
                self.stale |= resting.is_some();
                *resting = on.map(|index| Resting { index, since: now, is_told: false });
            }
        }
    }

    // --- What there is --------------------------------------------------------

    /// Has a thread ask which disks there are. It mostly knows at once; one
    /// that is slow or broken is not waited for.
    pub(super) fn ask_for_disks(&mut self) {
        if self.disks.asked.is_some() {
            self.disks.again = true;
            return;
        }
        let poster = self.window.poster();
        let mut asked = Asked::send(
            || volumes::list().map(volumes::for_people).map_err(fs::error),
            move || {
                // The window is looked at every now and then in any case.
                let _ = poster.post(ANSWERED);
            },
        );
        match asked.answer(AT_ONCE_MS) {
            Some(found) => self.disks_are_found(found),
            None => self.disks.asked = Some(asked),
        }
    }

    /// The answer to the question which disks there are.
    fn disks_are_found(&mut self, found: Result<Vec<Volume>, FsError>) {
        *self.disks.found.borrow_mut() = found;
        let gone = self.disks.no_longer_gone();
        let held_up = if self.disks_are_busy() { None } else { self.disks.held_up.take() };
        if [gone, held_up].into_iter().flatten().any(|words| words == self.message) {
            self.message.clear();
            self.stale = true;
        }
    }

    /// Says what cannot be done as long as a disk is being checked.
    fn say_until_checked(&mut self, words: &str) {
        self.say(words);
        self.disks.held_up = Some(words.into());
    }

    /// Shows the disks, with the one that is called `select` selected; an
    /// empty name stands for the one the system runs from.
    pub(super) fn show_disks(&mut self, select: Option<&str>) {
        let generation = fs::generation();
        self.disks.top = 0;
        self.disks.wanted = None;
        self.ask_for_disks();
        self.with_disk(Asking::nobody(), |model, disk| model.go_to(COMPUTER, disk));
        self.generation = generation;
        self.moved();
        if let Some(name) = select {
            self.select_disk(name);
        }
    }

    /// Selects the disk with this name, or does so as soon as the window knows
    /// which there are.
    pub(super) fn select_disk(&mut self, name: &str) {
        if self.disks.is_looking() {
            self.disks.wanted = Some(name.into());
            return;
        }
        let index = (0..self.model.entries().len())
            .find(|&index| self.disk_at(index).is_some_and(|disk| if name.is_empty() { disk.is_root } else { disk.name.eq_ignore_ascii_case(name) }));
        self.choose_disk(index);
    }

    /// If the disk is gone whose folder is shown, shows the disks that are
    /// there, and says what became of it.
    pub(super) fn leave_if_gone(&mut self) -> bool {
        let folder = String::from(self.model.folder());
        let Some(name) = path::volume_of(&folder) else {
            return false;
        };
        let Some(words) = act::what_became_of_disk(&folder) else {
            return false;
        };
        test_line!("explorer", "{words}");
        let generation = fs::generation();
        self.disks.top = 0;
        self.ask_for_disks();
        let gone = path::join(&path::join(path::ROOT, path::VOLUMES), name);
        self.with_disk(Asking::nobody(), |model, disk| model.leave(&gone, COMPUTER, disk));
        self.generation = generation;
        self.moved();
        self.message = shown(&words);
        self.disks.gone = Some((name.into(), self.message.clone()));
        true
    }

    /// Looks whether a disk has done what it was asked for.
    pub(super) fn follow_disks(&mut self) {
        if let Some(asked) = &mut self.disks.asked
            && let Some(found) = asked.answer(0)
        {
            self.disks.asked = None;
            self.disks_are_found(found);
            // The answer to the next question may be there at once: only then is what the
            // window knows shown.
            if core::mem::take(&mut self.disks.again) {
                self.ask_for_disks();
            }
            if self.in_computer() {
                let generation = self.generation;
                self.with_disk(Asking::nobody(), |model, disk| model.refresh(disk));
                self.generation = generation;
                if let Some(name) = self.disks.wanted.take().filter(|_| self.model.selected().is_none()) {
                    self.select_disk(&name);
                }
            }
        }
        if let Some(mut work) = self.disks.work.take() {
            match work.asked.answer(0) {
                Some(result) => self.work_is_done(work.disk, work.kind, result),
                None => self.disks.work = Some(work),
            }
        }
        if let Some(disk) = self.disks.checked.take_if(|disk| progress_of(disk).is_none()) {
            self.tell_findings(&disk);
        }
    }

    /// Whether how things stand with the disks that are shown changes from one
    /// moment to the next.
    pub(super) fn disks_are_busy(&self) -> bool {
        self.disks.found.borrow().as_ref().is_ok_and(|disks| disks.iter().any(|disk| disk.progress.is_some()))
    }

    // --- Doing something with a disk --------------------------------------------

    /// Sends a thread that has a disk do something, and says so.
    fn begin(&mut self, disk: Volume, kind: Kind, what: &str, ask: impl Fn() -> Result<(), FsError> + Send + Clone + 'static) {
        let poster = self.window.poster();
        let mut asked = Asked::send(ask, move || {
            let _ = poster.post(ANSWERED);
        });
        match asked.answer(AT_ONCE_MS) {
            Some(result) => self.work_is_done(disk, kind, result),
            None => {
                self.say(what);
                self.disks.work = Some(Work { disk, kind, asked });
            }
        }
    }

    /// Whether nothing can be begun because a disk is still doing something;
    /// says what that is.
    fn is_at_work(&mut self) -> bool {
        let Some(work) = &self.disks.work else {
            return false;
        };
        let what = match work.kind {
            Kind::Open | Kind::OpenToCheck => tf!("Opening {disk}...", disk = work.disk.title()),
            Kind::Eject => tf!("Closing {disk}...", disk = work.disk.title()),
        };
        self.say(&what);
        true
    }

    fn work_is_done(&mut self, disk: Volume, kind: Kind, result: Result<(), FsError>) {
        self.message.clear();
        self.stale = true;
        let verb = if kind == Kind::Eject { "closed" } else { "opened" };
        match &result {
            Ok(()) => test_line!("explorer", "{verb} {}", disk.name),
            Err(error) => test_line!("explorer", "{} was not {verb}: {error}", disk.name),
        }
        if self.in_computer() {
            self.sync();
        }
        let explain = |error| widgets::explain(error);
        match (kind, result) {
            (_, Err(error)) if error == fs::error(Error::DiskRemoved) => {
                self.message = tf!("The disk {disk} was taken out.", disk = disk.title());
                self.disks.gone = Some((disk.name, self.message.clone()));
            }
            // The user may be somewhere else by now.
            (Kind::Open, Ok(())) if self.in_computer() => self.go_to(&path_of(&disk)),
            (Kind::Open, Ok(())) => {}
            (Kind::OpenToCheck, Ok(())) => self.begin_check(&disk, false),
            (Kind::Open | Kind::OpenToCheck, Err(error)) => {
                let title = tf!("{disk} was not opened", disk = disk.title());
                self.tell(&title, explain(error));
            }
            (Kind::Eject, Ok(())) => {
                self.message = tf!("The disk {disk} was closed.", disk = disk.title());
                self.disks.gone = Some((disk.name, self.message.clone()));
            }
            (Kind::Eject, Err(error)) => {
                let title = tf!("{disk} cannot be taken out yet", disk = disk.title());
                let why = match error {
                    FsError::InUse => tr("A program is at work with something on it. Close that program and try again."),
                    error => explain(error),
                };
                self.tell(&title, why);
            }
        }
    }

    /// Shows what is on the disk that is selected, and has it opened first if
    /// it is closed.
    pub(super) fn open_disk(&mut self) {
        let Some(disk) = self.chosen_disk() else {
            return;
        };
        if disk.progress.is_some() {
            self.say_until_checked(&tf!("{disk} can be opened when the check is over.", disk = disk.title()));
        } else if let Some(folder) = &disk.path {
            self.go_to(folder);
        } else if !disk.can_be_opened() || disk.needs_password() {
            self.say(&tf!("{disk} cannot be opened: {why}", disk = disk.title(), why = shown(&about(&disk))));
        } else if !self.is_at_work() {
            let (id, what) = (disk.id, tf!("Opening {disk}...", disk = disk.title()));
            self.begin(disk, Kind::Open, &what, move || volumes::open(id).map_err(fs::error));
        }
    }

    /// Closes the disk that is selected, so that it can be taken out: all that
    /// is on it, if it has several volumes. That it can be taken out now says
    /// the system, in a notice.
    pub(super) fn eject_disk(&mut self) {
        let Some(disk) = self.chosen_disk().filter(Volume::can_be_taken_out) else {
            return;
        };
        if self.is_at_work() {
            return;
        }
        let is_checked = |other: &Volume| other.disk == disk.disk && other.progress.is_some();
        if self.disks.found.borrow().as_ref().is_ok_and(|disks| disks.iter().any(is_checked)) {
            self.say_until_checked(&tf!("{disk} can be taken out when the check is over.", disk = disk.title()));
            return;
        }
        let (id, what) = (disk.id, tf!("Closing {disk}...", disk = disk.title()));
        self.begin(disk, Kind::Eject, &what, move || volumes::take_out(id).map_err(fs::error));
    }

    // --- Looking for damage -------------------------------------------------------

    /// Whether the system can look for damage on this disk now.
    fn can_be_checked(disk: &Volume) -> bool {
        !disk.is_root
            && disk.progress.is_none()
            && matches!(disk.content, Content::Fat32 | Content::Duff)
            && (disk.path.is_some() || disk.can_be_opened() && !disk.needs_password())
    }

    /// Looks for damage on the disk that is selected, after a question.
    pub(super) fn check_disk(&mut self) {
        let Some(disk) = self.chosen_disk().filter(Self::can_be_checked) else {
            return;
        };
        if self.is_at_work() {
            return;
        }
        let question = Dialog::confirm(
            &tf!("Check {disk} for errors?", disk = disk.title()),
            tr("It can take some minutes. Until it is done, nothing on this disk can be opened."),
            &[tr("Check"), tr("Cancel")],
        );
        if self.ask(question).0 != 0 {
            return;
        }
        if disk.path.is_some() {
            self.begin_check(&disk, false);
        } else {
            let (id, what) = (disk.id, tf!("Opening {disk}...", disk = disk.title()));
            self.begin(disk, Kind::OpenToCheck, &what, move || volumes::open(id).map_err(fs::error));
        }
    }

    /// Begins a check, or a repair, and shows how far it is. A repair may cost files, of
    /// everybody: on a computer with users an administrator is asked for it.
    fn begin_check(&mut self, disk: &Volume, repairs: bool) {
        let begun = if repairs {
            // The panel with the question is gone from the window before the system asks one.
            self.refresh();
            let reason = said!("Repair the disk {disk}", disk = Plain(disk.title()));
            rights::with_administrator(&reason, || volumes::repair(disk.id))
        } else {
            volumes::check(disk.id)
        };
        if begun == Err(Error::Cancelled) {
            test_line!("explorer", "no administrator has allowed it");
            self.say(tr("No administrator has allowed it."));
            return;
        }
        if let Err(error) = begun.map_err(fs::error) {
            test_line!("explorer", "{} was not checked: {error}", disk.name);
            let why = match error {
                FsError::InUse => tr("The system checks one disk at a time. Try again when it is done with the other one."),
                error => widgets::explain(error),
            };
            self.tell(&tf!("{disk} was not checked", disk = disk.title()), why);
            return;
        }
        if self.in_computer() {
            self.sync();
        }
        let title =
            if repairs { tf!("Repairing {disk}", disk = disk.title()) } else { tf!("Checking {disk}", disk = disk.title()) };
        let words = tr("You can go on with something else: the File Explorer says what was found when it is done.");
        let mut dialog = Dialog::confirm(&title, words, &[tr("Hide")]);
        self.arrange();
        let window = self.window.clone();
        let chosen = dialog.run_while(&window, &mut |canvas| self.paint(canvas), &mut || progress_of(disk));
        self.window_is_back();
        if chosen.is_none() {
            self.tell_findings(disk);
        } else {
            self.disks.checked = Some(disk.clone());
        }
    }

    /// The check is over: says what was found, and offers a repair if there is
    /// something to be done.
    fn tell_findings(&mut self, disk: &Volume) {
        if self.in_computer() {
            self.sync();
        }
        let folder = path_of(disk);
        let title = tf!("Check of {disk}", disk = disk.title());
        let (Ok(now), Ok(found)) = (volumes::of(&folder), volumes::report(disk.id)) else {
            // Its disk is gone, or somebody has closed it by now.
            if let Some(words) = act::what_became_of_disk(&folder) {
                self.say(&shown(&words));
            }
            return;
        };
        let found = found.trim_end();
        // Only a volume of DuffOS can be put right by it, and the text of the
        // others says what to do instead.
        let is_damaged = now.is_damaged;
        if !is_damaged || disk.content != Content::Duff {
            let dialog = Dialog::message(&title, found);
            self.ask(if is_damaged { dialog.warning() } else { dialog });
            return;
        }
        let dialog = Dialog::confirm(&title, found, &[tr("Repair..."), tr("Close")]).warning();
        if self.ask(dialog).0 != 0 {
            return;
        }
        let question = Dialog::confirm(
            &tf!("Repair {disk}?", disk = disk.title()),
            tr("What the check says is lost cannot be brought back afterwards. Copy the files that can still be read to another disk first."),
            &[tr("Repair"), tr("Cancel")],
        );
        if self.ask(question.warning()).0 == 0 {
            self.begin_check(disk, true);
        }
    }

    // --- What there is to know about one ---------------------------------------------

    /// The menu for the disk that is selected.
    pub(super) fn disk_menu(&self) -> Vec<MenuItem> {
        let mut items = alloc::vec![MenuItem::new(OPEN, tr("Open")).shortcut("Enter")];
        let Some(disk) = self.chosen_disk() else {
            return items;
        };
        if disk.can_be_taken_out() {
            items.push(MenuItem::new(EJECT, tr("Safely remove")).icon(Icon::Eject));
        }
        items.extend([
            MenuItem::separator(),
            MenuItem::new(CHECK, tr("Check...")).enabled(Self::can_be_checked(&disk)),
            MenuItem::separator(),
            MenuItem::new(PROPERTIES, tr("Properties")).shortcut("Alt+Enter"),
        ]);
        items
    }

    /// What there is to know about the disk that is selected, or about the one
    /// whose top is shown.
    pub(super) fn disk_facts(&mut self) -> Option<Vec<(&'static str, String)>> {
        let disk = if self.in_computer() {
            // If there is only one, that is the one.
            let only = || self.disk_at(0).filter(|_| self.model.entries().len() == 1);
            self.chosen_disk().or_else(only)?
        } else {
            volumes::of(self.model.folder()).ok()?
        };
        let mut facts: Vec<(&'static str, String)> = Vec::new();
        facts.push((tr("Name"), disk.title().into()));
        facts.push((tr("Format"), format_of(disk.content)));
        facts.push((tr("Where"), disk.place()));
        if let Some(remark) = disk.remark() {
            facts.push((tr("State"), shown(&remark)));
        }
        if let Some(folder) = disk.path.as_deref().filter(|_| disk.progress.is_none()) {
            let counted = self
                .busy(tr("Counting..."), &mut Asking::nobody(), |files, go_on| ops::measure_while(files, folder, go_on));
            match counted {
                Ok(measure) => facts.push((tr("Contains"), several::contents(measure))),
                // The homes of the others are on it as well, and how much is in there is their affair.
                Err(Halt::Error(FsError::NotAllowed(_))) => {}
                Err(Halt::Error(error)) => facts.push((tr("Contains"), widgets::explain(error).into())),
                // The user does not want to wait for that.
                Err(Halt::Stopped) => {}
            }
        }
        facts.push((tr("Disk size"), words::size(disk.total_bytes)));
        if disk.path.is_some() {
            facts.push((tr("Free space"), words::size(disk.free_bytes)));
        }
        Some(facts)
    }

    /// What the status bar says about the disk that is selected.
    pub(super) fn about_chosen_disk(&self) -> String {
        self.chosen_disk().map_or(String::new(), |disk| alloc::format!("{} - {}, {}", disk.title(), tr("Disk"), shown(&about(&disk))))
    }
}

/// How many pixels of the bar of a disk are filled, and in which colour: as
/// much as the disk, or as far as the check of it is.
fn filled(disk: &Volume, width: i32) -> (i32, duffos_sdk::gui::color::Color) {
    let part = |of: u64, all: u64| (u128::from(of) * width as u128 / u128::from(all.max(1))) as i32;
    if let Some(progress) = disk.progress {
        return (part(u64::from(progress.min(1000)), 1000), theme::ACCENT_MARK);
    }
    let used = disk.total_bytes.saturating_sub(disk.free_bytes);
    // A disk with something on it shows that, however little it is.
    let filled = if used > 0 { part(used, disk.total_bytes).max(2).min(width) } else { 0 };
    // Another colour once less than a tenth of the disk is free.
    let color = if disk.free_bytes < disk.total_bytes / 10 { theme::DANGER } else { theme::ACCENT_MARK };
    (filled, color)
}

/// The folder at the top of a volume, whether it is open or not.
fn path_of(disk: &Volume) -> String {
    match &disk.path {
        Some(folder) => folder.clone(),
        None => path::join(&path::join(path::ROOT, path::VOLUMES), &disk.name),
    }
}

/// How far the check of a disk is, if there is one. Asks no disk.
fn progress_of(disk: &Volume) -> Option<u32> {
    volumes::of(&path_of(disk)).ok()?.progress
}

/// What people call the format of a disk.
fn format_of(content: Content) -> String {
    match content {
        Content::Encrypted => tf!("{format}, with a password", format = Content::Duff),
        Content::Unknown => tr("Unknown").into(),
        Content::Empty => tr("None").into(),
        known => known.to_string(),
    }
}
