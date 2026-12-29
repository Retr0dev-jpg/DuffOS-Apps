//! The pages: where each thing on them is, and how they are drawn. The same places
//! say what the mouse is on.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use drives::disks::{self, name_of};
use drives::picture::{self, Bar, INSET, LINE, TOP};
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{self, CELL_H, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Look, Touch};
use duffos_sdk::lang::{locale, shown, t, tf, tr};
use duffos_sdk::system;
use duffos_setup::{Choice, DiskView, Owner, Stripe, Way, Ways, What, version_on};

use crate::computer::Candidate;
use crate::view::{self, BAR, LEAST_PIECE};
use crate::work::Running;
use crate::{App, Outcome, Page, Ready, Stop};

/// Height of a disk in the list.
const ROW: i32 = 46;
/// Height of the line on which the size is chosen.
const SIZE_LINE: i32 = 26;
/// Blank space between two of the choices.
const CHOICE_GAP: i32 = 2;
/// The height of the letters of the recovery key.
const KEY_HEIGHT: usize = 32;
/// Where the words of a choice begin, behind its mark.
const CHOICE_INSET: i32 = 26;
/// What the boxes say on the page with the plan.
pub const ALONG: &str = t!("Take my files and settings along");
pub const OTHERS: &str = t!("And the accounts of all users, with their files");
pub const FAT32: &str = t!("Use FAT32, so that other systems can read the files");
const ENCRYPTED: &str = t!("Encrypt the disk: nobody reads it without its password, you included");
/// The same where other systems stay on the disk, which are not encrypted.
const ENCRYPTED_BESIDE: &str = t!("Encrypt the new partition: nobody reads it without its password");
pub const AGREE: &str = t!("I understand that everything on this disk is erased");

/// What the box says that encrypts: where the disk is not erased, others stay readable on it.
pub fn encrypted_words(way: Way) -> &'static str {
    if way == Way::Erase { ENCRYPTED } else { ENCRYPTED_BESIDE }
}

/// Where the parts are with which a size is chosen.
pub struct SizeLine {
    pub whole: Rect,
    pub track: Rect,
    pub value: i32,
    pub place: Option<Rect>,
}

/// What is on it, or why it cannot be used.
pub fn about_disk(candidate: &Candidate) -> String {
    match (candidate.refused(), &candidate.view) {
        (Some(why), _) => shown(&why).to_string(),
        (None, Ok(view)) => shown(&view.in_words()).to_string(),
        (None, Err(_)) => String::new(),
    }
}

/// What a choice is called.
pub fn title_of(what: What, view: &DiskView, repairs: usize) -> String {
    match what {
        What::Erase => tr("Use the whole disk").into(),
        What::Beside => tr("Install beside what is there").into(),
        What::Repair(number) if repairs > 1 => {
            let version = version_on(view, number).unwrap_or_default();
            tf!("Repair the DuffOS {version} on partition {number}", version = version, number = number)
        }
        What::Repair(_) | What::RepairNothing => tr("Repair the DuffOS that is there").into(),
        What::Bring(number) if repairs > 1 => {
            let version = system::version();
            tf!("Repair it on partition {number} and bring DuffOS {version}", version = version, number = number)
        }
        What::Bring(_) => {
            let version = system::version();
            tf!("Repair it and bring DuffOS {version}", version = version)
        }
    }
}

/// What a choice means, for one that can be made.
pub fn meaning_of(choice: &Choice, view: &DiskView) -> String {
    let there = match choice.what {
        What::Repair(number) | What::Bring(number) => version_on(view, number),
        _ => None,
    };
    match choice.what {
        What::Erase => match view.losses() {
            Some(losses) => tf!("Everything on it is erased: {losses}.", losses = shown(&losses)),
            None => tr("There is nothing on it.").into(),
        },
        What::Beside => tr("DuffOS goes into the free room. Every partition stays as it is.").into(),
        What::Bring(_) => {
            let (there, here) = (there.unwrap_or_default(), system::version());
            tf!(
                "DuffOS {there} is on this disk. The next start tries {here}, and goes back by itself if that does not work. Your files, your programs and your settings stay.",
                there = there,
                here = here
            )
        }
        // Whoever has started from a newer medium expects to have that version afterwards.
        What::Repair(_) | What::RepairNothing => match (there, &choice.version, system::version()) {
            (Some(there), Some(after), here) if !there.eq_ignore_ascii_case(&here) => {
                if after.eq_ignore_ascii_case(&there) {
                    tf!(
                        "DuffOS {there} is on this disk and stays version {there}; this medium has {here}. Your files, your programs and your settings stay.",
                        there = there,
                        here = here
                    )
                } else {
                    tf!(
                        "DuffOS {there} is on this disk, and lacks files. It becomes version {here}, which this medium has. Your files, your programs and your settings stay.",
                        there = there,
                        here = here
                    )
                }
            }
            _ => tr("Your files, your programs and your settings stay.").into(),
        },
    }
}

impl App {
    // --- Where things are ------------------------------------------------------------

    /// The buttons of the page, and whether each can be pressed.
    pub fn buttons(&self) -> Vec<(&'static str, bool)> {
        match self.page {
            Page::Looking => Vec::from([(tr("Next"), false), (tr("Cancel"), true)]),
            Page::Where => {
                let can = self.chosen().is_some_and(|candidate| candidate.refused().is_none());
                Vec::from([(tr("Next"), can), (tr("Cancel"), true)])
            }
            Page::How => {
                let can = self.ways.as_ref().is_some_and(|ways| ways.way().is_some());
                Vec::from([(tr("Next"), can), (tr("Back"), true), (tr("Cancel"), true)])
            }
            Page::Ready | Page::KeyBack => {
                let action = match self.ready.as_ref().map(|ready| ready.way) {
                    // There are two more pages.
                    _ if self.page == Page::Ready && self.is_to_be_encrypted() => tr("Next"),
                    Some(Way::Erase) => tr("Erase and install"),
                    Some(Way::Repair(_) | Way::Bring(_)) => tr("Repair"),
                    _ => tr("Install"),
                };
                Vec::from([(action, self.can_begin()), (tr("Back"), true), (tr("Cancel"), true)])
            }
            Page::Key => Vec::from([(tr("Next"), true), (tr("Back"), true), (tr("Cancel"), true)]),
            Page::Working => {
                let can = self.running.as_ref().is_some_and(Running::may_stop);
                Vec::from([(tr("Cancel"), can)])
            }
            Page::End => match &self.outcome {
                Some(outcome) => self.labels_of(outcome).into_iter().map(|label| (label, true)).collect(),
                None => Vec::new(),
            },
        }
    }

    /// Whether the plan is one for a disk that is encrypted.
    fn is_to_be_encrypted(&self) -> bool {
        self.encrypted_bytes().is_some()
    }

    fn button_rects(&self, bounds: Rect) -> Vec<Rect> {
        let y = bounds.h - INSET - theme::CONTROL_HEIGHT;
        let mut rects = Vec::new();
        let mut x = bounds.w - INSET;
        for (label, _) in self.buttons().iter().rev() {
            let width = widgets::button_width(label);
            x -= width;
            rects.push(Rect::new(x, y, width, theme::CONTROL_HEIGHT));
            x -= 8;
        }
        rects.reverse();
        rects
    }

    /// Between the heading and the buttons.
    fn content(&self, bounds: Rect) -> Rect {
        let bottom = bounds.h - INSET - theme::CONTROL_HEIGHT - 12;
        Rect::new(INSET, TOP, bounds.w - 2 * INSET, (bottom - TOP).max(ROW))
    }

    pub fn rows_in_view(&self, bounds: Rect) -> usize {
        (self.content(bounds).h / ROW).max(1) as usize
    }

    pub fn keep_disk_in_view(&mut self) {
        let rows = self.rows_in_view(self.bounds());
        self.scrolled = self.scrolled.min(self.disk).max((self.disk + 1).saturating_sub(rows));
    }

    /// The pieces of the disk as the page shows them: as it is, or as it will be.
    fn stripes(&self) -> Vec<Stripe> {
        match &self.ready {
            Some(Ready { plan: Ok(plan), .. }) => plan.after(),
            _ => self.view().map(DiskView::stripes).unwrap_or_default(),
        }
    }

    /// Where the picture of the disk ends, with the names below it.
    fn below_picture(&self, bounds: Rect) -> i32 {
        let content = self.content(bounds);
        let area = Rect::new(content.x, content.y + BAR + 10, content.w, 0);
        picture::names(None, area, &self.stripes(), 2) + 6
    }

    /// Between the names below the picture and the buttons: where the choices are, or
    /// as many of them as there is room for.
    pub fn ways_rect(&self, bounds: Rect) -> Rect {
        let content = self.content(bounds);
        let top = self.below_picture(bounds);
        Rect::new(content.x, top, content.w, (content.bottom() - top).max(2 * LINE))
    }

    /// How high the choices for a disk are if they are so many pixels wide.
    fn choice_heights(&self, width: i32) -> Vec<i32> {
        let (Some(ways), Some(view)) = (&self.ways, self.view()) else {
            return Vec::new();
        };
        let height = |(place, choice): (usize, &Choice)| {
            let words = match &choice.refused {
                Some(why) => shown(why).to_string(),
                None => meaning_of(choice, view),
            };
            let has_size = ways.chosen() == Some(place) && ways.room().is_some();
            let words = picture::paragraph_height(&words, width - CHOICE_INSET - 8);
            6 + LINE + words + 4 + if has_size { SIZE_LINE } else { 0 }
        };
        ways.choices().iter().enumerate().map(height).collect()
    }

    /// The choices for a disk, one below the other. Where there is no room for all,
    /// some are above or below [`Self::ways_rect`].
    pub fn choice_rects(&self, bounds: Rect) -> Vec<Rect> {
        let area = self.ways_rect(bounds);
        let all = |heights: &[i32]| heights.iter().map(|height| height + CHOICE_GAP).sum::<i32>() - CHOICE_GAP;
        let (mut width, mut heights) = (area.w, self.choice_heights(area.w));
        if all(&heights) > area.h {
            width -= theme::SCROLLBAR + 4;
            heights = self.choice_heights(width);
        }
        let mut y = area.y - self.scrolled as i32;
        let rect = |height: i32| {
            let rect = Rect::new(area.x, y, width, height);
            y += height + CHOICE_GAP;
            rect
        };
        heights.into_iter().map(rect).collect()
    }

    /// The part of the page that can be longer than its room, how much there is of it,
    /// and how much of that is in view: in disks, in pixels, or in lines of the plan.
    pub fn scrolls(&self, bounds: Rect) -> (Rect, usize, usize) {
        match self.page {
            Page::Where => {
                let count = self.computer.as_ref().map_or(0, |computer| computer.disks.len());
                (self.content(bounds), count, self.rows_in_view(bounds))
            }
            Page::How => {
                let (area, rects) = (self.ways_rect(bounds), self.choice_rects(bounds));
                let height = rects.first().zip(rects.last()).map_or(0, |(first, last)| last.bottom() - first.y);
                (area, height as usize, area.h as usize)
            }
            Page::Ready => {
                let (lines, rows) = self.plan_lines(bounds);
                (self.words_rect(bounds), lines.len(), rows)
            }
            Page::Looking | Page::Key | Page::KeyBack | Page::Working | Page::End => (Rect::new(0, 0, 0, 0), 0, 0),
        }
    }

    /// Where the size is chosen: at the foot of the choice it belongs to.
    pub fn size_line(&self, bounds: Rect) -> Option<SizeLine> {
        let ways = self.ways.as_ref()?;
        ways.room()?;
        let choice = *self.choice_rects(bounds).get(ways.chosen()?)?;
        let width = choice.w - CHOICE_INSET - 8;
        let whole = Rect::new(choice.x + CHOICE_INSET, choice.bottom() - SIZE_LINE - 4, width, SIZE_LINE);
        let mut right = whole.right();
        let place = (ways.rooms() > 1).then(|| {
            let width = widgets::button_width(tr("Another place"));
            right -= width;
            Rect::new(right, whole.y - 1, width, theme::CONTROL_HEIGHT)
        });
        // The value, and before it the line with the button that is moved.
        let value = right - 88;
        let left = whole.x + font::text_width(tr("Size")) + 24;
        let track = Rect::new(left, whole.y, (value - 20 - left).max(40), whole.h);
        Some(SizeLine { whole, track, value, place })
    }

    /// The boxes above the buttons of the page with the plan, from the top: which, what
    /// it says, whether it is ticked, and where it is.
    fn ticks(&self, bounds: Rect) -> Vec<(Stop, &'static str, bool, Rect)> {
        let Some(ready) = &self.ready else {
            return Vec::new();
        };
        let mut boxes = Vec::new();
        if !ready.way.is_repair() {
            boxes.push((Stop::Along, ALONG, self.boxes.along));
            if self.boxes.along && self.computer.as_ref().is_some_and(|computer| computer.all.is_some()) {
                boxes.push((Stop::Others, OTHERS, self.boxes.others));
            }
            boxes.push((Stop::Fat32, FAT32, self.boxes.fat32));
            boxes.push((Stop::Encrypted, encrypted_words(ready.way), self.boxes.encrypted));
        }
        if ready.way == Way::Erase {
            boxes.push((Stop::Agree, AGREE, ready.agreed));
        }
        let content = self.content(bounds);
        let top = content.bottom() + 4 - boxes.len() as i32 * (widgets::TICK_LINE + 4);
        let place = |(row, (stop, words, ticked)): (usize, (Stop, &'static str, bool))| {
            let width = (widgets::TICK_BOX + 8 + font::text_width(tr(words))).min(content.w);
            let y = top + row as i32 * (widgets::TICK_LINE + 4);
            (stop, words, ticked, Rect::new(content.x, y, width, widgets::TICK_LINE))
        };
        boxes.into_iter().enumerate().map(place).collect()
    }

    /// Where the recovery key is typed.
    fn field_rect(&self, bounds: Rect) -> Rect {
        let content = self.content(bounds);
        // Room for all of it: 47 signs.
        let width = (48 * font::CELL_W as i32 + 2 * theme::PADDING).min(content.w);
        Rect::new(content.x, content.y + LINE + 4, width, theme::CONTROL_HEIGHT)
    }

    /// Where the sentences of the plan are.
    fn words_rect(&self, bounds: Rect) -> Rect {
        let content = self.content(bounds);
        let top = self.below_picture(bounds);
        let bottom = self.ticks(bounds).first().map_or(content.bottom(), |(.., first)| first.y - 8);
        Rect::new(content.x, top, content.w, (bottom - top).max(LINE))
    }

    /// The sentences of the page with the plan, each with whether it says what is lost.
    fn sentences(&self) -> Vec<(String, bool)> {
        let Some(ready) = &self.ready else {
            return Vec::new();
        };
        let plan = match &ready.plan {
            Ok(plan) => plan,
            Err(why) => return Vec::from([(shown(why).to_string(), false)]),
        };
        if ready.asking.is_some() {
            // Whoever has seen by now that it is the wrong disk need not wait for that.
            return Vec::from([(tr("One moment... The system closes what is open on this disk.").into(), false)]);
        }
        let is_loss = self.view().is_some_and(|view| view.losses().is_some()) && ready.way == Way::Erase;
        let mut sentences = Vec::new();
        if let Some(error) = &ready.trouble {
            let error = shown(error);
            let words = tf!(
                "This disk cannot be written to now: {error}. Close what is using it, go back, and try again.",
                error = error
            );
            sentences.push((words, false));
        }
        for (place, words) in plan.in_words().iter().enumerate() {
            sentences.push((shown(words).to_string(), is_loss && place == 0));
        }
        sentences
    }

    /// The lines of the plan, and how many of them there is room for.
    pub fn plan_lines(&self, bounds: Rect) -> (Vec<view::PlanLine>, usize) {
        let area = self.words_rect(bounds);
        (view::plan_lines(&self.sentences(), area.w - theme::SCROLLBAR - 4), (area.h / LINE).max(1) as usize)
    }

    /// What can be used on the page and where it is, in the order in which the
    /// keyboard goes through it.
    pub fn stops(&self, bounds: Rect) -> Vec<(Stop, Rect)> {
        let mut stops = Vec::new();
        match self.page {
            Page::Where if self.computer.as_ref().is_some_and(|computer| !computer.disks.is_empty()) => {
                stops.push((Stop::List, self.content(bounds)));
            }
            Page::How => {
                stops.push((Stop::List, self.ways_rect(bounds)));
                if let Some(line) = self.size_line(bounds) {
                    let is_fixed = self.ways.as_ref().and_then(Ways::room).is_none_or(|room| room.is_fixed());
                    if !is_fixed {
                        let track = line.track;
                        stops.push((Stop::Size, Rect::new(track.x - 8, track.y, track.w + 16, track.h)));
                    }
                    stops.extend(line.place.map(|rect| (Stop::Place, rect)));
                }
            }
            Page::Ready => {
                stops.push((Stop::Words, self.words_rect(bounds)));
                stops.extend(self.ticks(bounds).into_iter().map(|(stop, .., rect)| (stop, rect)));
            }
            Page::KeyBack => stops.push((Stop::Typed, self.field_rect(bounds))),
            _ => {}
        }
        for (index, (rect, (_, can))) in self.button_rects(bounds).into_iter().zip(self.buttons()).enumerate() {
            if can {
                stops.push((Stop::Button(index), rect));
            }
        }
        stops
    }

    /// What a point of the window is on, and for a list which row of it.
    pub fn at(&self, x: i32, y: i32) -> Option<(Stop, usize)> {
        let bounds = self.bounds();
        // What of the choices is not in view is not there for the mouse either.
        if self.page == Page::How && y < self.content(bounds).bottom() && !self.ways_rect(bounds).contains(x, y) {
            return None;
        }
        // What lies on something else comes first.
        let (stop, rect) = self.stops(bounds).into_iter().rev().find(|(_, rect)| rect.contains(x, y))?;
        let row = match (stop, self.page) {
            (Stop::List, Page::Where) => {
                let row = self.scrolled + ((y - rect.y) / ROW) as usize;
                let count = self.computer.as_ref().map_or(0, |computer| computer.disks.len());
                (row < count && row < self.scrolled + self.rows_in_view(bounds)).then_some(row)?
            }
            (Stop::List, _) => self.choice_rects(bounds).iter().position(|rect| rect.contains(x, y))?,
            _ => 0,
        };
        Some((stop, row))
    }

    // --- Drawing ---------------------------------------------------------------------

    pub fn paint(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        let about_chosen = || self.chosen().map(|chosen| name_of(&chosen.disk)).unwrap_or_default();
        let (heading, about) = match self.page {
            Page::Looking => (tr("Install DuffOS"), tr("Looking at the disks of this computer...").into()),
            Page::Where => {
                let about = tr("Nothing is written before you have read the plan and agreed to it.");
                (tr("Where should DuffOS go?"), about.into())
            }
            Page::How => (tr("What should be done with this disk?"), about_chosen()),
            Page::Ready if self.ready.as_ref().is_some_and(|ready| ready.way.is_repair()) => {
                (tr("Ready to repair"), about_chosen())
            }
            Page::Ready => (tr("Ready to install"), about_chosen()),
            Page::Key => (tr("The recovery key of the disk"), tr("It opens the disk if the password is forgotten.").into()),
            Page::KeyBack => (tr("Type the recovery key"), tr("The system asks for the password of the disk next.").into()),
            Page::Working if self.is_repair => (tr("Repairing DuffOS"), about_chosen()),
            Page::Working => (tr("Installing DuffOS"), about_chosen()),
            Page::End => (self.outcome.as_ref().map_or("", |outcome| self.heading_of(outcome)), about_chosen()),
        };
        picture::heading(&mut painter, bounds, Icon::InstallDisk, heading, &about);
        match self.page {
            Page::Looking => {}
            Page::Where => self.paint_disks(&mut painter, bounds),
            Page::How => self.paint_ways(&mut painter, bounds),
            Page::Ready => self.paint_plan(&mut painter, bounds),
            Page::Key => self.paint_key(&mut painter, bounds),
            Page::KeyBack => self.paint_key_back(&mut painter, bounds),
            Page::Working => self.paint_progress(&mut painter, bounds),
            Page::End => self.paint_end(&mut painter, bounds),
        }
        self.scrollbar.paint(&mut painter, false);
        let is_there = |index: usize| self.focus == Stop::Button(index);
        for (index, (rect, (label, can))) in self.button_rects(bounds).into_iter().zip(self.buttons()).enumerate() {
            let look = if index == 0 && self.page != Page::Working { Look::Primary } else { Look::Plain };
            let hovered = self.hovered.is_some_and(|(stop, _)| stop == Stop::Button(index));
            let touch = Touch::new(hovered, self.pressed == Some(Stop::Button(index)));
            let touch = touch.focused(is_there(index)).disabled(!can);
            widgets::button(&mut painter, rect, label, look, touch);
        }
    }

    fn paint_disks(&self, painter: &mut Painter<'_, '_>, bounds: Rect) {
        let content = self.content(bounds);
        let Some(computer) = &self.computer else {
            return;
        };
        if computer.disks.is_empty() {
            let words = tr("There is no disk in this computer that DuffOS can be installed on.");
            picture::paragraph(painter, content, words, theme::TEXT);
            return;
        }
        let rows = self.rows_in_view(bounds);
        let is_long = computer.disks.len() > rows;
        let width = content.w - if is_long { theme::SCROLLBAR + 4 } else { 0 };
        for (place, candidate) in computer.disks.iter().enumerate().skip(self.scrolled).take(rows) {
            let rect = Rect::new(content.x, content.y + (place - self.scrolled) as i32 * ROW, width, ROW - 2);
            let is_refused = candidate.refused().is_some();
            if place == self.disk {
                painter.round(rect, theme::RADIUS_CONTROL, theme::SELECTION);
                if self.focus == Stop::List {
                    painter.stroke(rect, theme::RADIUS_CONTROL, theme::ACCENT_MARK);
                }
            } else if self.hovered == Some((Stop::List, place)) {
                painter.round(rect, theme::RADIUS_CONTROL, theme::HOVER);
            }
            let icon = disks::icon_of(&candidate.disk);
            let (icon_x, icon_y) = (rect.x + 8, rect.y + (rect.h - icons::HUGE as i32) / 2);
            painter.icon_faint(icon, icons::HUGE, icon_x, icon_y, theme::TEXT, if is_refused { 110 } else { 255 });

            let usual = (theme::TEXT, theme::TEXT_MUTED);
            let (text, muted) = if is_refused { (theme::TEXT_FAINT, theme::TEXT_FAINT) } else { usual };
            let left = icon_x + icons::HUGE as i32 + 10;
            let right = rect.right() - 10;
            let y = rect.y + 4;
            let connection = disks::connection_of(&candidate.disk);
            let from = right - font::text_width(&connection);
            painter.text_fitted(left, y, &name_of(&candidate.disk), from - left - 12, text, Weight::Bold);
            painter.text(from, y, &connection, muted);
            painter.text_fitted(left, y + LINE + 1, &about_disk(candidate), right - left, muted, Weight::Regular);
        }
    }

    /// The picture of the disk and the names below it.
    fn paint_picture(&self, painter: &mut Painter<'_, '_>, bounds: Rect) {
        let content = self.content(bounds);
        let stripes = self.stripes();
        let room = self.ways.as_ref().and_then(Ways::room).filter(|_| self.page == Page::How);
        let bar = Bar { stripes: &stripes, least: LEAST_PIECE, room: room.map(|room| (room, Owner::DuffOs)), chosen: None };
        bar.paint(painter, Rect::new(content.x, content.y, content.w, BAR));
        let area = Rect::new(content.x, content.y + BAR + 10, content.w, 0);
        picture::names(Some(painter), area, &stripes, 2);
    }

    fn paint_ways(&self, painter: &mut Painter<'_, '_>, bounds: Rect) {
        self.paint_picture(painter, bounds);
        let (Some(ways), Some(view)) = (&self.ways, self.view()) else {
            return;
        };
        let area = self.ways_rect(bounds);
        let mut part = painter.canvas().region(area);
        let painter = &mut Painter::with_origin(&mut part, area.x, area.y);
        for (place, (choice, rect)) in ways.choices().iter().zip(self.choice_rects(bounds)).enumerate() {
            let (is_chosen, can) = (ways.chosen() == Some(place), choice.refused.is_none());
            if is_chosen {
                painter.round(rect, theme::RADIUS_CONTROL, theme::SELECTION);
            } else if can && self.hovered == Some((Stop::List, place)) {
                painter.round(rect, theme::RADIUS_CONTROL, theme::HOVER);
            }
            let has_keyboard = self.focus == Stop::List && (is_chosen || ways.chosen().is_none() && place == 0);
            if has_keyboard {
                painter.stroke(rect, theme::RADIUS_CONTROL, theme::ACCENT_MARK);
            }
            view::round_mark(painter, rect.x + 5, rect.y + 6, is_chosen, can);
            let (title, words) = (title_of(choice.what, view, ways.repairs()), match &choice.refused {
                Some(why) => shown(why).to_string(),
                None => meaning_of(choice, view),
            });
            let (x, y, width) = (rect.x + CHOICE_INSET, rect.y + 6, rect.w - CHOICE_INSET - 8);
            let color = if can { theme::TEXT } else { theme::TEXT_FAINT };
            painter.text_fitted(x, y, &title, width, color, Weight::Bold);
            let area = Rect::new(x, y + LINE, width, rect.h - LINE);
            picture::paragraph(painter, area, &words, theme::TEXT_MUTED);
        }
        if let (Some(line), Some(room)) = (self.size_line(bounds), ways.room()) {
            let y = line.whole.y + (line.whole.h - CELL_H as i32) / 2;
            painter.text(line.whole.x, y, tr("Size"), theme::TEXT);
            if !room.is_fixed() {
                picture::slider(painter, line.track, room, self.focus == Stop::Size);
            }
            painter.bold(line.value, y, &locale().size(room.run().bytes()), theme::TEXT);
            if let Some(rect) = line.place {
                let hovered = self.hovered.is_some_and(|(stop, _)| stop == Stop::Place);
                let touch = Touch::new(hovered, self.pressed == Some(Stop::Place)).focused(self.focus == Stop::Place);
                widgets::button(painter, rect, tr("Another place"), Look::Plain, touch);
            }
        }
    }

    fn paint_plan(&self, painter: &mut Painter<'_, '_>, bounds: Rect) {
        self.paint_picture(painter, bounds);
        let area = self.words_rect(bounds);
        let (lines, rows) = self.plan_lines(bounds);
        view::plan(painter, area, &lines, self.scrolled);
        if self.focus == Stop::Words && lines.len() > rows {
            painter.stroke(area.inset(-4), theme::RADIUS_CONTROL, theme::ACCENT_MARK);
        }
        for (stop, words, ticked, rect) in self.ticks(bounds) {
            let hovered = self.hovered.is_some_and(|(over, _)| over == stop);
            widgets::tick_box(painter, rect, rect.right(), tr(words), ticked, hovered, self.focus == stop);
        }
    }

    /// The recovery key in large letters, in two lines.
    fn paint_key(&self, painter: &mut Painter<'_, '_>, bounds: Rect) {
        let content = self.content(bounds);
        let words = tr("Write it down, and keep it away from the computer. Whoever has it can read the disk.");
        let mut y = picture::paragraph(painter, content, words, theme::TEXT) + 16;
        let halves = self.key.as_ref().and_then(|key| key.split_at_checked(key.len().div_ceil(2)));
        for half in halves.map(<[&str; 2]>::from).into_iter().flatten() {
            painter.tall_text(content.x, y, half, KEY_HEIGHT, theme::TEXT);
            y += KEY_HEIGHT as i32 + 8;
        }
        let rest = Rect::new(content.x, y + 8, content.w, content.bottom() - y - 8);
        let words = tr("It is shown only now. On the next page you type it, so that it is certain that you have it. If the password and this key are both lost, all files on the disk are lost with them.");
        picture::paragraph(painter, rest, words, theme::TEXT_MUTED);
    }

    fn paint_key_back(&self, painter: &mut Painter<'_, '_>, bounds: Rect) {
        let content = self.content(bounds);
        painter.text(content.x, content.y, tr("Recovery key"), theme::TEXT);
        self.typed.paint(painter);
        let y = self.field_rect(bounds).bottom() + 10;
        let rest = Rect::new(content.x, y, content.w, content.bottom() - y);
        match &self.wrong {
            Some(why) => picture::paragraph(painter, rest, why, theme::DANGER),
            None => {
                let words = tr("Small letters are as good as capital ones, and the lines between them can be left out.");
                picture::paragraph(painter, rest, words, theme::TEXT_MUTED)
            }
        };
    }

    fn paint_progress(&self, painter: &mut Painter<'_, '_>, bounds: Rect) {
        let content = self.content(bounds);
        let Some(running) = &self.running else {
            return;
        };
        running.paint(painter, content, self.was_warned);
    }

    fn paint_end(&self, painter: &mut Painter<'_, '_>, bounds: Rect) {
        let content = self.content(bounds);
        let Some(outcome) = &self.outcome else {
            return;
        };
        let is_done = matches!(outcome, Outcome::Done(_));
        let icon = if is_done { Icon::Info } else { Icon::Warning };
        painter.icon(icon, icons::LARGE, content.x, content.y, theme::ACCENT);
        let x = content.x + icons::LARGE as i32 + 10;
        let mut y = content.y + 2;
        for words in self.words_of(outcome) {
            let area = Rect::new(x, y, content.right() - x, content.bottom() - y);
            y = picture::paragraph(painter, area, &words, theme::TEXT) + 8;
        }
    }

    pub fn draw(&mut self) {
        self.place_scrollbar();
        self.typed.set_focused(self.focus == Stop::Typed);
        self.typed.place(self.field_rect(self.bounds()));
        self.window.set_title(tr("Install DuffOS"));
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
    }

    /// The bar at the right stands for what there is now, which changes with the size of
    /// the window, the disk, the plan and the language.
    fn place_scrollbar(&mut self) {
        let (area, all, in_view) = self.scrolls(self.bounds());
        self.scrolled = self.scrolled.min(all.saturating_sub(in_view));
        let rect = Rect::new(area.right() - theme::SCROLLBAR, area.y, theme::SCROLLBAR, area.h);
        self.scrollbar.set(rect, all, in_view, self.scrolled);
    }
}
