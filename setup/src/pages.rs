//! The pages: where each thing on them is, and how they are drawn. The same places
//! say what the mouse is on.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_sdk::disk::Bus;
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{self, CELL_H, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Look, Scrollbar, Touch};
use duffos_sdk::lang::{locale, shown, t, tf, tr};
use duffos_setup::{DiskView, Stripe, Way};

use crate::computer::Candidate;
use crate::view::{self, BAR, INSET, LINE, TOP};
use crate::ways::{self, Ways, What};
use crate::work::{self, Running};
use crate::{App, Outcome, Page, Ready, Stop};

/// Height of a disk in the list.
const ROW: i32 = 46;
/// Height of the line on which the size is chosen.
const SIZE_LINE: i32 = 26;
/// Blank space between two of the choices.
const CHOICE_GAP: i32 = 8;
/// Where the words of a choice begin, behind its mark.
const CHOICE_INSET: i32 = 26;
/// What the two boxes say on the page with the plan.
pub const ALONG: &str = t!("Take my files and settings along");
pub const AGREE: &str = t!("I understand that everything on this disk is erased");

/// Where the parts are with which a size is chosen.
pub struct SizeLine {
    pub whole: Rect,
    pub track: Rect,
    pub value: i32,
    pub place: Option<Rect>,
}

/// What a disk calls itself, and how large it is.
pub fn name_of(candidate: &Candidate) -> String {
    let name = if candidate.disk.name.is_empty() { tr("A disk without a name") } else { &candidate.disk.name };
    format!("{name} ({})", locale().size(candidate.disk.sectors * 512))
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
            let version = ways::version_on(view, number).unwrap_or_default();
            tf!("Repair the DuffOS {version} on partition {number}", version = version, number = number)
        }
        What::Repair(_) | What::RepairNothing => tr("Repair the DuffOS that is there").into(),
    }
}

/// What a choice means, for one that can be made.
pub fn meaning_of(what: What, view: &DiskView) -> String {
    match what {
        What::Erase => match view.losses() {
            Some(losses) => tf!("Everything on it is erased: {losses}.", losses = shown(&losses)),
            None => tr("There is nothing on it.").into(),
        },
        What::Beside => tr("DuffOS goes into the free room. Every partition stays as it is.").into(),
        What::Repair(_) | What::RepairNothing => tr("Your files, your programs and your settings stay.").into(),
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
            Page::Ready => {
                let action = match self.ready.as_ref().map(|ready| ready.way) {
                    Some(Way::Erase) => tr("Erase and install"),
                    Some(Way::Repair(_)) => tr("Repair"),
                    _ => tr("Install"),
                };
                Vec::from([(action, self.can_begin()), (tr("Back"), true), (tr("Cancel"), true)])
            }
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
        self.top = self.top.min(self.disk).max((self.disk + 1).saturating_sub(rows));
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
        view::names(None, area, &self.stripes(), 2) + 6
    }

    /// The choices for a disk, one below the other.
    pub fn choice_rects(&self, bounds: Rect) -> Vec<Rect> {
        let (Some(ways), Some(view)) = (&self.ways, self.view()) else {
            return Vec::new();
        };
        let content = self.content(bounds);
        let mut y = self.below_picture(bounds);
        let mut rects = Vec::new();
        for (place, choice) in ways.choices.iter().enumerate() {
            let words = match &choice.refused {
                Some(why) => shown(why).to_string(),
                None => meaning_of(choice.what, view),
            };
            let mut height = 6 + LINE + view::paragraph_height(&words, content.w - CHOICE_INSET - 8) + 4;
            if ways.chosen == Some(place) && ways.room().is_some() {
                height += SIZE_LINE;
            }
            rects.push(Rect::new(content.x, y, content.w, height));
            y += height + CHOICE_GAP - 6;
        }
        rects
    }

    /// Where the size is chosen: at the foot of the choice it belongs to.
    pub fn size_line(&self, bounds: Rect) -> Option<SizeLine> {
        let ways = self.ways.as_ref()?;
        ways.room()?;
        let choice = *self.choice_rects(bounds).get(ways.chosen?)?;
        let width = choice.w - CHOICE_INSET - 8;
        let whole = Rect::new(choice.x + CHOICE_INSET, choice.bottom() - SIZE_LINE - 4, width, SIZE_LINE);
        let mut right = whole.right();
        let place = (ways.rooms.len() > 1).then(|| {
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

    /// The two boxes above the buttons of the page with the plan.
    fn tick_rects(&self, bounds: Rect) -> (Option<Rect>, Option<Rect>) {
        let Some(ready) = &self.ready else {
            return (None, None);
        };
        let content = self.content(bounds);
        let line = |row: i32, words: &str| {
            let width = (widgets::TICK_BOX + 8 + font::text_width(words)).min(content.w);
            Rect::new(content.x, content.bottom() - row * (widgets::TICK_LINE + 4) + 4, width, widgets::TICK_LINE)
        };
        match ready.way {
            Way::Repair(_) => (None, None),
            Way::Beside(_) => (Some(line(1, tr(ALONG))), None),
            Way::Erase => (Some(line(2, tr(ALONG))), Some(line(1, tr(AGREE)))),
        }
    }

    /// Where the sentences of the plan are.
    fn words_rect(&self, bounds: Rect) -> Rect {
        let content = self.content(bounds);
        let top = self.below_picture(bounds);
        let bottom = self.tick_rects(bounds).0.map_or(content.bottom(), |along| along.y - 8);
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
                let rects = self.choice_rects(bounds);
                if let (Some(first), Some(last)) = (rects.first(), rects.last()) {
                    stops.push((Stop::List, first.union(last)));
                }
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
                let (along, agree) = self.tick_rects(bounds);
                stops.extend(along.map(|rect| (Stop::Along, rect)));
                stops.extend(agree.map(|rect| (Stop::Agree, rect)));
            }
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
        // What lies on something else comes first.
        let (stop, rect) = self.stops(bounds).into_iter().rev().find(|(_, rect)| rect.contains(x, y))?;
        let row = match (stop, self.page) {
            (Stop::List, Page::Where) => {
                let row = self.top + ((y - rect.y) / ROW) as usize;
                let count = self.computer.as_ref().map_or(0, |computer| computer.disks.len());
                (row < count && row < self.top + self.rows_in_view(bounds)).then_some(row)?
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
        let about_chosen = || self.chosen().map(name_of).unwrap_or_default();
        let (heading, about) = match self.page {
            Page::Looking => (tr("Install DuffOS"), tr("Looking at the disks of this computer...").into()),
            Page::Where => {
                let about = tr("Nothing is written before you have read the plan and agreed to it.");
                (tr("Where should DuffOS go?"), about.into())
            }
            Page::How => (tr("What should be done with this disk?"), about_chosen()),
            Page::Ready if self.ready.as_ref().is_some_and(|ready| matches!(ready.way, Way::Repair(_))) => {
                (tr("Ready to repair"), about_chosen())
            }
            Page::Ready => (tr("Ready to install"), about_chosen()),
            Page::Working if self.is_repair => (tr("Repairing DuffOS"), about_chosen()),
            Page::Working => (tr("Installing DuffOS"), about_chosen()),
            Page::End => (self.outcome.as_ref().map_or("", |outcome| self.heading_of(outcome)), about_chosen()),
        };
        view::heading(&mut painter, bounds, heading, &about);
        match self.page {
            Page::Looking => {}
            Page::Where => self.paint_disks(&mut painter, bounds),
            Page::How => self.paint_ways(&mut painter, bounds),
            Page::Ready => self.paint_plan(&mut painter, bounds),
            Page::Working => self.paint_progress(&mut painter, bounds),
            Page::End => self.paint_end(&mut painter, bounds),
        }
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
            view::paragraph(painter, content, words, theme::TEXT);
            return;
        }
        let rows = self.rows_in_view(bounds);
        let is_long = computer.disks.len() > rows;
        let width = content.w - if is_long { theme::SCROLLBAR + 4 } else { 0 };
        for (place, candidate) in computer.disks.iter().enumerate().skip(self.top).take(rows) {
            let rect = Rect::new(content.x, content.y + (place - self.top) as i32 * ROW, width, ROW - 2);
            let is_refused = candidate.refused().is_some();
            if place == self.disk {
                painter.round(rect, theme::RADIUS_CONTROL, theme::SELECTION);
                if self.focus == Stop::List {
                    painter.stroke(rect, theme::RADIUS_CONTROL, theme::ACCENT_MARK);
                }
            } else if self.hovered == Some((Stop::List, place)) {
                painter.round(rect, theme::RADIUS_CONTROL, theme::HOVER);
            }
            let is_stick = candidate.disk.removable || candidate.disk.bus == Bus::Usb;
            let icon = if is_stick { Icon::Stick } else { Icon::Disk };
            let (icon_x, icon_y) = (rect.x + 8, rect.y + (rect.h - icons::HUGE as i32) / 2);
            painter.icon_faint(icon, icons::HUGE, icon_x, icon_y, theme::TEXT, if is_refused { 110 } else { 255 });

            let usual = (theme::TEXT, theme::TEXT_MUTED);
            let (text, muted) = if is_refused { (theme::TEXT_FAINT, theme::TEXT_FAINT) } else { usual };
            let left = icon_x + icons::HUGE as i32 + 10;
            let right = rect.right() - 10;
            let y = rect.y + 4;
            let connection = candidate.connection();
            let from = right - font::text_width(&connection);
            painter.text_fitted(left, y, &name_of(candidate), from - left - 12, text, Weight::Bold);
            painter.text(from, y, &connection, muted);
            painter.text_fitted(left, y + LINE + 1, &about_disk(candidate), right - left, muted, Weight::Regular);
        }
        if is_long {
            let mut bar = Scrollbar::new(true);
            let rect = Rect::new(content.right() - theme::SCROLLBAR, content.y, theme::SCROLLBAR, content.h);
            bar.set(rect, computer.disks.len(), rows, self.top);
            bar.paint(painter, false);
        }
    }

    /// The picture of the disk and the names below it.
    fn paint_picture(&self, painter: &mut Painter<'_, '_>, bounds: Rect) {
        let content = self.content(bounds);
        let stripes = self.stripes();
        let room = self.ways.as_ref().and_then(Ways::room).filter(|_| self.page == Page::How);
        view::disk(painter, Rect::new(content.x, content.y, content.w, BAR), &stripes, room);
        let area = Rect::new(content.x, content.y + BAR + 10, content.w, 0);
        view::names(Some(painter), area, &stripes, 2);
    }

    fn paint_ways(&self, painter: &mut Painter<'_, '_>, bounds: Rect) {
        self.paint_picture(painter, bounds);
        let (Some(ways), Some(view)) = (&self.ways, self.view()) else {
            return;
        };
        let bottom = self.content(bounds).bottom();
        for (place, (choice, rect)) in ways.choices.iter().zip(self.choice_rects(bounds)).enumerate() {
            let (is_chosen, can) = (ways.chosen == Some(place), choice.refused.is_none());
            if is_chosen {
                painter.round(rect, theme::RADIUS_CONTROL, theme::SELECTION);
            } else if can && self.hovered == Some((Stop::List, place)) {
                painter.round(rect, theme::RADIUS_CONTROL, theme::HOVER);
            }
            let has_keyboard = self.focus == Stop::List && (is_chosen || ways.chosen.is_none() && place == 0);
            if has_keyboard {
                painter.stroke(rect, theme::RADIUS_CONTROL, theme::ACCENT_MARK);
            }
            view::round_mark(painter, rect.x + 5, rect.y + 6, is_chosen, can);
            let (title, words) = (title_of(choice.what, view, ways.repairs()), match &choice.refused {
                Some(why) => shown(why).to_string(),
                None => meaning_of(choice.what, view),
            });
            let (x, y, width) = (rect.x + CHOICE_INSET, rect.y + 6, rect.w - CHOICE_INSET - 8);
            let color = if can { theme::TEXT } else { theme::TEXT_FAINT };
            painter.text_fitted(x, y, &title, width, color, Weight::Bold);
            let area = Rect::new(x, y + LINE, width, (rect.h - LINE).min(bottom - y - LINE));
            view::paragraph(painter, area, &words, theme::TEXT_MUTED);
        }
        if let (Some(line), Some(room)) = (self.size_line(bounds), ways.room()) {
            let y = line.whole.y + (line.whole.h - CELL_H as i32) / 2;
            painter.text(line.whole.x, y, tr("Size"), theme::TEXT);
            if !room.is_fixed() {
                view::slider(painter, line.track, room, self.focus == Stop::Size);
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
        let top = self.ready.as_ref().map_or(0, |ready| ready.top);
        view::plan(painter, area, &lines, top);
        self.scrollbar.paint(painter, false);
        if self.focus == Stop::Words && lines.len() > rows {
            painter.stroke(area.inset(-4), theme::RADIUS_CONTROL, theme::ACCENT_MARK);
        }
        let agreed = self.ready.as_ref().is_some_and(|ready| ready.agreed);
        let (along, agree) = self.tick_rects(bounds);
        let boxes = [(Stop::Along, along, ALONG, self.along), (Stop::Agree, agree, AGREE, agreed)];
        for (stop, rect, words, ticked) in boxes {
            if let Some(rect) = rect {
                let hovered = self.hovered.is_some_and(|(over, _)| over == stop);
                widgets::tick_box(painter, rect, rect.right(), tr(words), ticked, hovered, self.focus == stop);
            }
        }
    }

    fn paint_progress(&self, painter: &mut Painter<'_, '_>, bounds: Rect) {
        let content = self.content(bounds);
        let Some(running) = &self.running else {
            return;
        };
        let (step, done) = running.at();
        let bar = Rect::new(content.x, content.y + 8, content.w, 10);
        view::progress(painter, bar, done, work::WHOLE);
        let says = if running.is_stopping() { tr("Stopping...").into() } else { format!("{}...", shown(&step)) };
        painter.text_fitted(content.x, bar.bottom() + 12, &says, content.w, theme::TEXT_MUTED, Weight::Regular);
        let y = bar.bottom() + 12 + 2 * LINE;
        painter.icon(Icon::Warning, icons::LARGE, content.x, y, theme::ACCENT);
        let x = content.x + icons::LARGE as i32 + 10;
        let line = Rect::new(x, y, content.right() - x, icons::LARGE as i32);
        let color = if self.was_warned { theme::DANGER } else { theme::TEXT };
        painter.text_fitted(x, text_y(line), tr("Do not turn the computer off."), line.w, color, Weight::Bold);
        let area = Rect::new(x, line.bottom() + 8, line.w, content.bottom() - line.bottom() - 8);
        view::paragraph(painter, area, tr("You can go on working in other windows meanwhile."), theme::TEXT_MUTED);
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
            y = view::paragraph(painter, area, &words, theme::TEXT) + 8;
        }
    }

    pub fn draw(&mut self) {
        self.place_scrollbar();
        self.window.set_title(tr("Install DuffOS"));
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
    }

    /// The bar beside the plan stands for the lines there are now, which changes with
    /// the size of the window, the plan and the language.
    fn place_scrollbar(&mut self) {
        let bounds = self.bounds();
        if self.page != Page::Ready {
            self.scrollbar = Scrollbar::new(true);
            return;
        }
        let (lines, rows) = self.plan_lines(bounds);
        let area = self.words_rect(bounds);
        if let Some(ready) = &mut self.ready {
            ready.top = ready.top.min(lines.len().saturating_sub(rows));
            let rect = Rect::new(area.right() - theme::SCROLLBAR, area.y, theme::SCROLLBAR, area.h);
            self.scrollbar.set(rect, lines.len(), rows, ready.top);
        }
    }
}
