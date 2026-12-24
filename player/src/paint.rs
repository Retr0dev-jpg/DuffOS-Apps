//! What the window of Player looks like.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_player::list::Repeat;
use duffos_player::player::{Now, Wrong};
use duffos_player::time as clock;
use duffos_sdk::files::path;
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{self, CELL_W, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::widgets::{self, Look, Slider, Touch};
use duffos_sdk::gui::{theme, view};
use duffos_sdk::lang::{shown, tf, tr};

use super::cover::SIDE;
use super::sound::Why;
use super::{Front, NEXT, OPEN, PLAY, PREVIOUS, REPEAT, Target};

/// Width of a character, and height of a line of text.
const CELL: i32 = CELL_W as i32;
const LINE: i32 = 20;
/// Blank space at the edges.
const EDGE: i32 = 14;
/// Side of the cover.
const COVER: i32 = SIDE as i32;
/// Height of the upper part, with the cover and what the song is called.
const HEAD: i32 = COVER + 2 * EDGE;
/// Height of the strip with the place in the song.
const STRIP: i32 = 34;
/// Room for a time of an hour and more in it, and for one of a thousand hours. Longer than
/// that is only what a file says that lies.
const TIME: i32 = 7 * CELL;
const MOST_TIME: i32 = 10 * CELL;
const GAP: i32 = 6;
/// Height of a row of the list.
const ROW: i32 = theme::ROW_HEIGHT;
/// Height of the bar at the bottom, and side of a button in it.
const BAR: i32 = 56;
const BUTTON: i32 = 34;
/// Side of the button that plays: it is what one looks for.
const PLAY_SIDE: i32 = 40;
/// Width of the slider for the volume, and room for "100 %" behind it.
const VOLUME: i32 = 100;
const PERCENT: i32 = 5 * CELL;
const SMALL: i32 = icons::SMALL as i32;

/// Where everything is.
pub(super) struct Layout {
    /// The button that opens a file.
    open: Rect,
    /// Where the words about the song are.
    words: Rect,
    pub(super) strip: Rect,
    /// The slider in the strip, and room for a time on each side of it.
    place: Rect,
    time: i32,
    list: Rect,
    /// How many rows the list shows.
    pub(super) rows: usize,
    /// The lines under it.
    status: Rect,
    bar: Rect,
    volume: Rect,
    /// Before, play, next, and what is repeated.
    buttons: [(u16, Rect); 4],
}

impl Front {
    pub(super) fn layout(&self) -> Layout {
        let (width, height) = self.size;
        let open = Rect::new(width - EDGE - BUTTON, EDGE, BUTTON, theme::CONTROL_HEIGHT);
        let left = EDGE + COVER + EDGE;
        let words = Rect::new(left, EDGE, open.x - EDGE - left, COVER);
        let strip = Rect::new(0, HEAD, width, STRIP);
        let time = self.length_ms().map_or(0, |length| font::text_width(&clock(length))).clamp(TIME, MOST_TIME);
        let ends = EDGE + time + GAP;
        let place = Rect::new(ends, strip.y + 4, width - 2 * ends, Slider::HEIGHT);
        let bar = Rect::new(0, height - BAR, width, BAR);
        let lines = self.status_lines(width).len().max(1) as i32;
        let status = Rect::new(0, bar.y - lines * LINE - 8, width, lines * LINE + 8);
        let list = Rect::new(0, strip.bottom(), width, (status.y - strip.bottom()).max(0));

        let row = |x: i32, side: i32| Rect::new(x, bar.y + (BAR - side) / 2, side, side);
        let next = row(width - EDGE - BUTTON, BUTTON);
        let play = row(next.x - 6 - PLAY_SIDE, PLAY_SIDE);
        let previous = row(play.x - 6 - BUTTON, BUTTON);
        let repeat = row(previous.x - EDGE - BUTTON, BUTTON);
        let volume = Rect::new(EDGE + SMALL + 8, bar.y + (BAR - Slider::HEIGHT) / 2, VOLUME, Slider::HEIGHT);
        Layout {
            open,
            words,
            strip,
            place,
            time,
            list,
            rows: (list.h / ROW).max(1) as usize,
            status,
            bar,
            volume,
            buttons: [(PREVIOUS, previous), (PLAY, play), (NEXT, next), (REPEAT, repeat)],
        }
    }

    /// Puts the sliders and the scroll bar where they are, at what they stand at.
    pub(super) fn arrange(&mut self) {
        let layout = self.layout();
        // Where the end is not known there is nothing to choose from.
        let length = self.length_ms().unwrap_or(0);
        self.place.set(layout.place, self.place_ms(), length);
        self.level.set(layout.volume, self.volume.into(), 100);
        let count = self.seen.list.len();
        self.top = self.top.min(count.saturating_sub(layout.rows));
        let bar = Rect::new(layout.list.right() - theme::SCROLLBAR, layout.list.y, theme::SCROLLBAR, layout.list.h);
        self.scrollbar.set(bar, count, layout.rows, self.top);
    }

    fn row_rect(&self, layout: &Layout, row: usize) -> Rect {
        let width = layout.list.w - if self.scrollbar.needed() { theme::SCROLLBAR } else { 0 };
        Rect::new(layout.list.x, layout.list.y + row as i32 * ROW, width, ROW)
    }

    /// Where the button is that opens the first file, while there is none.
    fn first_button(layout: &Layout) -> Rect {
        let width = widgets::button_width(tr("Open..."));
        Rect::new((layout.list.w - width) / 2, layout.list.y + layout.list.h / 2 + 4, width, theme::CONTROL_HEIGHT)
    }

    pub(super) fn target_at(&self, x: i32, y: i32) -> Target {
        let layout = self.layout();
        let first = self.seen.list.is_empty() && Self::first_button(&layout).contains(x, y);
        if first || layout.open.contains(x, y) {
            return Target::Button(OPEN);
        }
        if let Some((command, _)) = layout.buttons.iter().find(|(_, rect)| rect.contains(x, y)) {
            return Target::Button(*command);
        }
        if self.place.contains(x, y) {
            return Target::Place;
        }
        // The loudspeaker beside the slider belongs to it.
        let volume = Rect::new(0, layout.bar.y, layout.volume.right() + PERCENT, BAR);
        if self.level.contains(x, y) || volume.contains(x, y) && x < layout.volume.x {
            return Target::Volume;
        }
        if self.scrollbar.needed() && self.scrollbar.contains(x, y) {
            return Target::Scrollbar;
        }
        if !layout.list.contains(x, y) {
            return Target::Nothing;
        }
        let row = self.top + ((y - layout.list.y) / ROW) as usize;
        if row < self.seen.list.len() && row < self.top + layout.rows { Target::Row(row) } else { Target::List }
    }

    // --- Words ---------------------------------------------------------------------------

    /// What the lines under the list say if something is wrong: as many as that takes.
    fn status_lines(&self, width: i32) -> Vec<String> {
        let words = match (&self.seen.shown.wrong, &self.seen.nothing_in) {
            (Some(Wrong::File { path, why }), _) => {
                let name = path::file_name(path).unwrap_or(path);
                match why {
                    Why::Disk(error) => tf!("{name} could not be read. {why}", name = name, why = widgets::explain(*error)),
                    Why::Media(error) => tf!("{name} cannot be played: {why}.", name = name, why = shown(error).to_string()),
                }
            }
            (Some(Wrong::Sound(error)), _) => tf!("Nothing can be played: {why}.", why = shown(error).to_string()),
            (None, Some(folder)) => tf!("There is nothing to play in {folder}.", folder = folder),
            (None, None) => return Vec::new(),
        };
        let columns = ((width - 2 * EDGE) / CELL).max(1) as usize;
        widgets::wrap(&words, columns)
    }

    /// What is said about what the pointer is over.
    fn hint(&self) -> Option<&'static str> {
        match self.hover {
            Target::Button(OPEN) if !self.seen.list.is_empty() => Some(tr("Open another file (Ctrl+O)")),
            Target::Button(PREVIOUS) => Some(tr("Previous (Ctrl+Left)")),
            Target::Button(PLAY) if self.seen.shown.now == Now::Playing => Some(tr("Pause (Space)")),
            Target::Button(PLAY) => Some(tr("Play (Space)")),
            Target::Button(NEXT) => Some(tr("Next (Ctrl+Right)")),
            Target::Button(REPEAT) => Some(self.repeat_words()),
            Target::Volume => Some(tr("Volume of Player (+ and -)")),
            _ => None,
        }
    }

    /// The two times at the ends of the strip, and where the knob is.
    pub(super) fn strip_now(&self) -> String {
        let length = self.length_ms().unwrap_or(0);
        let place = self.place_ms();
        // How long a song is, is what the file says, and that can be any number.
        let knob = (u128::from(place) * self.size.0.unsigned_abs() as u128).checked_div(length.into()).unwrap_or(0);
        format!("{} {knob} {length}", place / 1000)
    }

    // --- Drawing -------------------------------------------------------------------------

    pub(super) fn paint(&self, canvas: &mut Canvas<'_>) {
        let layout = self.layout();
        let painter = &mut Painter::new(canvas);
        painter.fill(Rect::new(0, 0, layout.strip.w, layout.list.y), theme::CHROME);
        self.paint_head(painter, &layout);
        self.paint_strip(painter, &layout);
        self.paint_list(painter, &layout);
        self.paint_status(painter, &layout);
        self.paint_bar(painter, &layout);
    }

    fn touch(&self, target: Target) -> Touch {
        Touch::new(self.hover == target, self.pressed == Some(target))
    }

    /// The cover, what the song is called and whose it is.
    fn paint_head(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        let shown = &self.seen.shown;
        // While the user waits for a file, this is about that one.
        let song = if self.says_opening { &self.seen.opening } else { &shown.path }.as_deref();
        let cover = self.seen.covers.iter().find(|cover| Some(cover.path.as_str()) == song);
        match cover {
            Some(cover) => {
                let mut pixels = cover.pixels.clone();
                view::lay(&mut pixels, cover.rect.w as usize, (0, 0), [theme::CHROME; 2]);
                painter.image(EDGE + cover.rect.x, EDGE + cover.rect.y, &pixels, cover.rect.w as usize);
            }
            None => {
                let tile = Rect::new(EDGE, EDGE, COVER, COVER);
                painter.round(tile, theme::RADIUS_PANEL, theme::SELECTION);
                painter.icon_centred(Icon::Music, icons::HUGE, tile, theme::ACCENT_MARK);
            }
        }
        widgets::icon_button(painter, layout.open, Icon::Folder, self.touch(Target::Button(OPEN)));

        let mut lines: Vec<(&str, Weight)> = Vec::new();
        let tags = shown.info.as_ref().filter(|_| !self.says_opening).map(|info| &info.tags);
        let name = song.map(|song| path::file_name(song).unwrap_or(song));
        let title = tags.and_then(|tags| tags.title.as_deref()).or(name);
        if self.says_opening {
            // Before that it is looked for, and its folder is read.
            lines.extend(title.map(|title| (title, Weight::Bold)));
            lines.push((tr("Opening the file..."), Weight::Regular));
        } else {
            lines.push((title.unwrap_or_else(|| tr("Nothing is playing")), Weight::Bold));
        }
        if let Some(tags) = tags {
            lines.extend([&tags.artist, &tags.album].into_iter().flatten().map(|line| (line.as_str(), Weight::Regular)));
        }
        let mut y = layout.words.y + (layout.words.h - lines.len() as i32 * LINE) / 2;
        for (line, weight) in lines {
            let color = if weight == Weight::Bold { theme::TEXT } else { theme::TEXT_MUTED };
            painter.text_fitted(layout.words.x, y + 2, line, layout.words.w, color, weight);
            y += LINE;
        }
    }

    /// How far the song is, and how long.
    pub(super) fn paint_strip(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        painter.fill(layout.strip, theme::CHROME);
        painter.fill(Rect::new(0, layout.strip.bottom() - 1, layout.strip.w, 1), theme::DIVIDER);
        self.place.paint(painter, self.touch(Target::Place));
        if self.says_opening || self.seen.shown.info.is_none() {
            return;
        }
        // While the knob is held, where letting go of it leads.
        let place = if self.place.is_held() { self.place.value() } else { self.place_ms() };
        let y = text_y(layout.place);
        painter.text_fitted(EDGE, y, &clock(place), layout.time, theme::TEXT_MUTED, Weight::Regular);
        if let Some(length) = self.length_ms() {
            let length = clock(length);
            let x = layout.strip.w - EDGE - font::text_width(&length).min(layout.time);
            painter.text_fitted(x, y, &length, layout.time, theme::TEXT_MUTED, Weight::Regular);
        }
    }

    fn paint_list(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        painter.fill(layout.list, theme::SURFACE);
        let list = &self.seen.list;
        if list.is_empty() {
            let button = Self::first_button(layout);
            let words = tr("Open music, or drop it here");
            let x = ((layout.list.w - font::text_width(words)) / 2).max(EDGE);
            painter.text_fitted(x, button.y - 32, words, layout.list.w - 2 * EDGE, theme::TEXT, Weight::Regular);
            let touch = Touch::new(self.hover == Target::Button(OPEN), self.pressed == Some(Target::Button(OPEN)));
            widgets::button(painter, button, tr("Open..."), Look::Primary, touch);
        }
        for row in 0..layout.rows {
            let at = self.top + row;
            let area = self.row_rect(layout, row);
            let Some(file) = list.path(at).filter(|_| area.bottom() <= layout.list.bottom()) else { break };
            let band = Rect::new(area.x + 4, area.y + 1, area.w - 8, area.h - 2);
            if at == self.chosen {
                painter.round(band, theme::RADIUS_CONTROL, if self.has_focus { theme::SELECTION } else { theme::HOVER_CHROME });
            } else if self.hover == Target::Row(at) {
                painter.round(band, theme::RADIUS_CONTROL, theme::HOVER);
            }
            let is_current = list.current() == Some(at);
            let (icon, color) = match self.seen.shown.now {
                _ if list.is_bad(at) => (Icon::Warning, theme::DANGER),
                Now::Playing if is_current => (Icon::Play, theme::ACCENT_MARK),
                Now::Paused if is_current => (Icon::Pause, theme::ACCENT_MARK),
                _ => (Icon::Music, theme::TEXT_MUTED),
            };
            painter.icon(icon, icons::SMALL, EDGE, area.y + (ROW - SMALL) / 2, color);
            let x = EDGE + SMALL + 8;
            let weight = if is_current { Weight::Bold } else { Weight::Regular };
            let name = path::file_name(file).unwrap_or(file);
            painter.text_fitted(x, text_y(area), name, area.right() - 8 - x, theme::TEXT, weight);
        }
        self.scrollbar.paint(painter, self.hover == Target::Scrollbar);
        if self.takes == Some(true) {
            painter.stroke(layout.list.inset(2), theme::RADIUS_CONTROL, theme::ACCENT_MARK);
        }
    }

    /// The lines under the list: what is wrong, or what the pointer is over, or what is known
    /// about the file.
    fn paint_status(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        painter.fill(layout.status, theme::SURFACE);
        let mut line = Rect::new(EDGE, layout.status.y + 4, layout.status.w - 2 * EDGE, LINE);
        if let Some(hint) = self.hint() {
            painter.text_fitted(line.x, text_y(line), hint, line.w, theme::TEXT_MUTED, Weight::Regular);
            return;
        }
        let wrong = self.status_lines(self.size.0);
        for words in &wrong {
            painter.text_fitted(line.x, text_y(line), words, line.w, theme::DANGER, Weight::Regular);
            line.y += LINE;
        }
        if !wrong.is_empty() {
            return;
        }
        if !self.seen.is_heard {
            let words = tr("There is no device to hear it with.");
            painter.text_fitted(line.x, text_y(line), words, line.w, theme::DANGER, Weight::Regular);
            return;
        }
        let mut right = line.right();
        if let Some(info) = &self.seen.shown.info {
            let facts = format!("{}, {} Hz", info.format, info.rate);
            right -= font::text_width(&facts);
            painter.text(right, text_y(line), &facts, theme::TEXT_MUTED);
        }
        if let Some(at) = self.seen.list.current() {
            let place = tf!("{place} of {count}", place = at + 1, count = self.seen.list.len());
            painter.text_fitted(line.x, text_y(line), &place, right - line.x - CELL, theme::TEXT_MUTED, Weight::Regular);
        }
    }

    /// How loud this program is, and the buttons.
    fn paint_bar(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        painter.fill(layout.bar, theme::CHROME);
        painter.fill(Rect::new(0, layout.bar.y, layout.bar.w, 1), theme::DIVIDER);
        let loudspeaker = match self.volume {
            0 => Icon::SoundNone,
            1..=33 => Icon::SoundLow,
            34..=66 => Icon::SoundMiddle,
            _ => Icon::Sound,
        };
        painter.icon(loudspeaker, icons::SMALL, EDGE, layout.bar.y + (BAR - SMALL) / 2, theme::TEXT);
        self.level.paint(painter, self.touch(Target::Volume));
        let percent = format!("{} %", self.volume);
        painter.text(layout.volume.right() + 8, text_y(layout.volume), &percent, theme::TEXT_MUTED);

        for (command, rect) in layout.buttons {
            let touch = self.touch(Target::Button(command)).disabled(!self.can(command));
            match command {
                PLAY => self.paint_play(painter, rect, touch),
                REPEAT => {
                    // It stays pressed in while something is repeated.
                    if self.repeat != Repeat::Off && !touch.hovered {
                        painter.round(rect, theme::RADIUS_CONTROL, theme::SELECTION);
                    }
                    let icon = if self.repeat == Repeat::One { Icon::RepeatOne } else { Icon::Repeat };
                    widgets::icon_button(painter, rect, icon, touch);
                }
                PREVIOUS => widgets::icon_button(painter, rect, Icon::SkipBack, touch),
                _ => widgets::icon_button(painter, rect, Icon::SkipForward, touch),
            }
        }
    }

    /// The round button that plays and stops.
    fn paint_play(&self, painter: &mut Painter<'_, '_>, rect: Rect, touch: Touch) {
        let ground = match (touch.disabled, touch.pressed, touch.hovered) {
            (true, ..) => theme::BORDER,
            (_, true, _) => theme::ACCENT.blend(theme::SHADE, 60),
            (_, _, true) => theme::ACCENT.blend(theme::SHADE, 25),
            _ => theme::ACCENT,
        };
        painter.round(rect, rect.w / 2, ground);
        let icon = if self.seen.shown.now == Now::Playing { Icon::Pause } else { Icon::Play };
        let color = if touch.disabled { theme::ON_DISABLED } else { theme::ON_ACCENT };
        painter.icon_centred(icon, icons::LARGE, rect, color);
    }
}
