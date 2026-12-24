//! What the window of the PDF Viewer looks like, and where everything in it is.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::color::Color;
use duffos_sdk::gui::font::{self, CELL_W, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Look, Touch};
use duffos_sdk::lang::{locale, t, tf, tr};
use pdf::{Part, Way, stretch};

use super::desk::Fault;
use super::document::{Document, Kept};
use super::{BUTTONS, FINDING, Focus, Held, OPEN, OUTLINE, Spotted, TOOLS, Viewer, ZOOMS};

/// Width of a character.
const CELL: i32 = CELL_W as i32;
/// Height of the line at the top and of the one for finding words, and of the bar at the
/// bottom.
const LINE: i32 = 40;
const BAR: i32 = 44;
/// Width of a button.
const BUTTON: i32 = 34;
/// Blank space at the edges, and between two groups of buttons.
const EDGE: i32 = 10;
/// Blank space between two buttons.
const SPACE: i32 = 2;
/// Width of the field with the number of the page, and of the words behind it.
const NUMBER: i32 = 56;
const COUNT: i32 = 11 * CELL;
/// Width of the button with the zoom.
const ZOOM: i32 = 76;
/// Width of the outline, where the window is wide enough for it, and height of a line of it.
const SIDE: i32 = 240;
const ROW: i32 = 24;
/// How far a heading is to the right of the one it is below, and how deep that goes.
const INDENT: i32 = 14;
const DEEPEST: usize = 6;
/// Height of a line of text on a page or in the middle of the window, and the most characters
/// it has.
const TEXT_LINE: i32 = 20;
const COLUMNS: i32 = 60;

/// Paper is white, whatever the colours of the windows are.
const PAPER: Color = Color::hex(0x00FF_FFFF);
const INK: Color = Color::hex(0x005F_6B73);
/// What was marked, what was found, and what of that is shown. The letters shine through.
const MARKED: (Color, u8) = (Color::hex(0x002C_6CB0), 80);
const FOUND: (Color, u8) = (Color::hex(0x00F5_C552), 110);
const SHOWN: (Color, u8) = (Color::hex(0x00E8_7A1C), 130);

/// Where the parts of the window are.
#[derive(Clone, Copy)]
pub struct Areas {
    /// The line at the top, and what is in it.
    pub line: Rect,
    pub page_field: Rect,
    pub zoom: Rect,
    /// The line for finding words.
    pub find: Rect,
    pub find_field: Rect,
    /// The outline, and the scroll bar beside it.
    pub side: Rect,
    pub side_bar: Rect,
    /// Where the pages are, and their scroll bars.
    pub room: Rect,
    pub down: Rect,
    pub across: Rect,
    pub bar: Rect,
}

impl Default for Areas {
    fn default() -> Self {
        Self::of((0, 0), false, false, false)
    }
}

impl Areas {
    pub fn of((width, height): (i32, i32), has_find: bool, has_side: bool, has_across: bool) -> Self {
        let control = |x: i32, y: i32, width: i32| Rect::new(x, y + (LINE - theme::CONTROL_HEIGHT) / 2, width, theme::CONTROL_HEIGHT);
        let line = Rect::new(0, 0, width, LINE);
        let page_field = control(EDGE + BUTTON + EDGE, 0, NUMBER);
        let zoom = control(page_field.right() + COUNT, 0, ZOOM);
        let find = Rect::new(0, LINE, width, if has_find { LINE } else { 0 });
        let bar = Rect::new(0, height - BAR, width, BAR);
        let top = find.bottom();
        let body = (bar.y - top).max(0);
        let side = Rect::new(0, top, if has_side { SIDE.min(width / 2) } else { 0 }, body);
        let across = if has_across { theme::SCROLLBAR } else { 0 };
        let room = Rect::new(side.right(), top, (width - side.w - theme::SCROLLBAR).max(0), (body - across).max(0));
        Self {
            line,
            page_field,
            zoom,
            find,
            find_field: control(EDGE, LINE, (width - 2 * EDGE - 3 * (BUTTON + SPACE) - 14 * CELL).clamp(80, 300)),
            side,
            side_bar: Rect::new((side.right() - theme::SCROLLBAR).max(0), top, theme::SCROLLBAR.min(side.w), body),
            room,
            down: Rect::new(room.right(), top, theme::SCROLLBAR, room.h),
            across: Rect::new(room.x, room.bottom(), room.w, across),
            bar,
        }
    }
}

/// The zoom, as people read it.
pub fn percent(zoom: f64) -> i32 {
    (zoom + 0.5) as i32
}

impl Viewer {
    /// The buttons with a picture: what each does, what is said about it, and where it is.
    fn buttons(&self) -> Vec<(u16, Icon, &'static str, Rect)> {
        let areas = &self.areas;
        let mut buttons = Vec::with_capacity(12);
        let row = |buttons: &mut Vec<_>, group: &[(u16, Icon, &'static str)], mut x: i32, y: i32| {
            for &(command, icon, hint) in group {
                buttons.push((command, icon, hint, Rect::new(x, y, BUTTON, theme::CONTROL_HEIGHT)));
                x += BUTTON + SPACE;
            }
            x
        };
        let y = areas.page_field.y;
        row(&mut buttons, &[(OUTLINE, Icon::Outline, t!("Outline (O)"))], EDGE, y);
        row(&mut buttons, &TOOLS, areas.line.right() - EDGE - TOOLS.len() as i32 * (BUTTON + SPACE), y);
        if self.find.is_some() {
            row(&mut buttons, &FINDING, areas.find_field.right() + EDGE, areas.find_field.y);
        }
        let count: usize = BUTTONS.iter().map(|group| group.len()).sum();
        let mut x = areas.bar.right() - EDGE - count as i32 * (BUTTON + SPACE) - (BUTTONS.len() as i32 - 1) * EDGE;
        for group in BUTTONS {
            x = row(&mut buttons, group, x, areas.bar.y + (BAR - theme::CONTROL_HEIGHT) / 2) + EDGE;
        }
        buttons
    }

    /// Where the button is that opens the first document.
    fn open_button(&self) -> Rect {
        let width = font::text_width(tr("Open...")) + 4 * CELL;
        let room = self.areas.room;
        Rect::new(room.x + (room.w - width) / 2, room.y + room.h / 2 + 4, width, theme::CONTROL_HEIGHT)
    }

    /// How many lines of the outline are seen.
    pub(super) fn lines(&self) -> usize {
        (self.areas.side.h / ROW).max(0) as usize
    }

    pub(super) fn spotted_at(&self, x: i32, y: i32) -> Spotted {
        let areas = &self.areas;
        if let Some((command, ..)) = self.buttons().into_iter().find(|(.., rect)| rect.contains(x, y)) {
            return Spotted::Button(command);
        }
        if self.document.is_some() {
            if areas.page_field.contains(x, y) {
                return Spotted::PageField;
            }
            if areas.zoom.contains(x, y) {
                return Spotted::Button(ZOOMS);
            }
        } else if self.source.is_none() && self.open_button().contains(x, y) {
            return Spotted::Button(OPEN);
        }
        if self.find.is_some() && areas.find_field.contains(x, y) {
            return Spotted::FindField;
        }
        if self.side.contains(x, y) {
            return Spotted::Side;
        }
        if areas.side.contains(x, y) {
            let line = self.first + ((y - areas.side.y) / ROW) as usize;
            let count = self.document.as_ref().and_then(|document| document.outline.as_ref()).map_or(0, Vec::len);
            return if line < count { Spotted::Heading(line) } else { Spotted::Nothing };
        }
        if self.down.contains(x, y) {
            return Spotted::Down;
        }
        if self.across.contains(x, y) {
            return Spotted::Across;
        }
        if areas.room.contains(x, y) { Spotted::Pages } else { Spotted::Nothing }
    }

    fn touch(&self, command: u16) -> Touch {
        let is_pressed = self.held == Held::Button(command) || command == OUTLINE && self.has_side;
        Touch::new(self.hover == Spotted::Button(command), is_pressed).disabled(!self.can(command))
    }

    pub(super) fn paint(&self, canvas: &mut Canvas<'_>) {
        let areas = self.areas;
        self.paint_room(&mut canvas.region(areas.room));
        let mut painter = Painter::new(canvas);
        for bar in [areas.down, areas.across] {
            painter.fill(bar, theme::CHROME);
        }
        // Where the two of them meet there is nothing.
        painter.fill(Rect::new(areas.down.x, areas.down.bottom(), areas.down.w, areas.across.h), theme::CHROME);
        self.down.paint(&mut painter, self.hover == Spotted::Down);
        self.across.paint(&mut painter, self.hover == Spotted::Across);
        if areas.side.w > 0 {
            self.paint_side(&mut painter);
        }
        self.paint_line(&mut painter);
        if self.find.is_some() {
            self.paint_find(&mut painter);
        }
        self.paint_bar(&mut painter);
        for (command, icon, _, rect) in self.buttons() {
            widgets::icon_button(&mut painter, rect, icon, self.touch(command));
        }
        if self.takes == Some(true) {
            painter.stroke(areas.room.inset(2), theme::RADIUS_CONTROL, theme::ACCENT_MARK);
        }
    }

    // --- The pages ---------------------------------------------------------------------

    /// Draws what is in the middle. The canvas is that part of the window.
    fn paint_room(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        canvas.clear(theme::CHROME.to_native());
        let has_waited = self.waits.is_some_and(|(_, said)| said);
        let Some(document) = &self.document else {
            let mut painter = Painter::new(canvas);
            if let Some(words) = &self.wrong {
                paint_words(&mut painter, bounds, Some(Icon::Warning), words, theme::TEXT);
            } else if self.source.is_some() {
                if has_waited {
                    paint_words(&mut painter, bounds, None, &tf!("Opening {name}...", name = self.name()), theme::TEXT);
                }
            } else {
                let text = tr("Open a PDF document");
                painter.bold((bounds.w - font::text_width(text)) / 2, bounds.h / 2 - 28, text, theme::TEXT);
                let button = self.open_button().translate(-self.areas.room.x, -self.areas.room.y);
                widgets::button(&mut painter, button, tr("Open..."), Look::Primary, self.touch(OPEN));
            }
            return;
        };
        let mut part = Vec::new();
        for page in document.visible(bounds) {
            self.paint_page(canvas, document, page, has_waited, &mut part);
        }
    }

    fn paint_page(&self, canvas: &mut Canvas<'_>, document: &Document, page: usize, has_waited: bool, part: &mut Vec<u32>) {
        let bounds = canvas.bounds();
        let rect = document.page_rect(page, bounds);
        let mut painter = Painter::new(canvas);
        painter.stroke(Rect::new(rect.x - 1, rect.y - 1, rect.w + 2, rect.h + 2), 0, theme::BORDER);
        match document.kept.iter().find(|kept| kept.wanted.0 == page) {
            Some(Kept { sheet, .. }) if (sheet.width as i32, sheet.height as i32) == (rect.w, rect.h) => {
                painter.image(rect.x, rect.y, &sheet.pixels, sheet.width as usize);
            }
            Some(Kept { sheet, .. }) => {
                let seen = rect.intersect(&bounds);
                let (left, top) = (seen.x - rect.x, seen.y - rect.y);
                let wanted = Part { whole: (rect.w, rect.h), left, top, width: seen.w, height: seen.h };
                stretch(&sheet.pixels, sheet.width as usize, wanted, part);
                painter.image(seen.x, seen.y, part, seen.w.max(1) as usize);
            }
            None => {
                painter.fill(rect, PAPER);
                let words = match document.faults.get(&page) {
                    Some(Fault::NoMemory) => tr("There is not enough memory for this page."),
                    Some(Fault::TooSlow) => tr("This page takes too long to be drawn."),
                    Some(Fault::Fatal) => tr("This page cannot be shown. It is damaged, or needs too much memory."),
                    None if has_waited => tr("The page is being drawn..."),
                    None => "",
                };
                paint_words(&mut painter, rect.intersect(&bounds), None, words, INK);
            }
        }

        let mut tint = |spots: &mut dyn Iterator<Item = Rect>, (color, strength): (Color, u8)| {
            spots.for_each(|spot| painter.tint(spot, color, strength));
        };
        if let Some(find) = &self.find {
            for (place, (_, spots)) in find.hits.range((page, 0)..(page + 1, 0)) {
                let colour = if find.current == Some(*place) { SHOWN } else { FOUND };
                tint(&mut spots.iter().map(|spot| document.spot_rect(page, spot, bounds)), colour);
            }
        }
        if let Some((text, _)) = document.texts.get(&page) {
            let spots = text.spots(document.marked_on(page));
            tint(&mut spots.iter().map(|spot| document.spot_rect(page, spot, bounds)), MARKED);
        }
    }

    // --- Around them ---------------------------------------------------------------------

    fn paint_side(&self, painter: &mut Painter<'_, '_>) {
        let area = self.areas.side;
        painter.fill(area, theme::SURFACE);
        painter.fill(Rect::new(area.right() - 1, area.y, 1, area.h), theme::DIVIDER);
        let Some(document) = &self.document else { return };
        let headings = document.outline.as_deref().unwrap_or_default();
        let here = document.heading(self.areas.room);
        let right = if self.side.needed() { self.areas.side_bar.x } else { area.right() - 1 };
        for (at, heading) in headings.iter().enumerate().skip(self.first).take(self.lines() + 1) {
            let row = Rect::new(area.x, area.y + (at - self.first) as i32 * ROW, right - area.x, ROW).intersect(&area);
            if here == Some(at) {
                painter.fill(row, theme::SELECTION);
            } else if self.hover == Spotted::Heading(at) {
                painter.fill(row, theme::HOVER);
            }
            if self.focus == Focus::Side && self.line == at {
                painter.stroke(row, 0, theme::ACCENT_MARK);
            }
            let x = row.x + EDGE + heading.level.min(DEEPEST) as i32 * INDENT;
            let colour = if heading.target.is_some() { theme::TEXT } else { theme::TEXT_MUTED };
            let weight = if heading.level == 0 { Weight::Bold } else { Weight::Regular };
            if row.h == ROW {
                painter.text_fitted(x, text_y(row), &heading.title, right - 4 - x, colour, weight);
            }
        }
        self.side.paint(painter, self.hover == Spotted::Side);
    }

    /// The line at the top: the page, and the zoom. The buttons are drawn with the others.
    fn paint_line(&self, painter: &mut Painter<'_, '_>) {
        let areas = &self.areas;
        painter.fill(areas.line, theme::CHROME_INACTIVE);
        painter.fill(Rect::new(0, areas.line.bottom() - 1, areas.line.w, 1), theme::DIVIDER);
        self.page_field.paint(painter);
        let Some(document) = &self.document else { return };
        let count = tf!("of {count}", count = locale().grouped(document.strip.count() as u64));
        let x = areas.page_field.right() + CELL;
        painter.text_fitted(x, text_y(areas.line), &count, COUNT - 2 * CELL, theme::TEXT, Weight::Regular);

        let (rect, touch) = (areas.zoom, self.touch(ZOOMS));
        if touch.hovered {
            painter.round(rect, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
        }
        let words = tf!("{percent} %", percent = percent(document.zoom));
        let sign = icons::SMALL as i32;
        painter.text(rect.right() - sign - CELL - font::text_width(&words), text_y(rect), &words, theme::TEXT);
        painter.icon(Icon::ChevronDown, icons::SMALL, rect.right() - sign - 4, rect.y + (rect.h - sign) / 2, theme::TEXT_MUTED);
    }

    fn paint_find(&self, painter: &mut Painter<'_, '_>) {
        let areas = &self.areas;
        let Some(find) = &self.find else { return };
        painter.fill(areas.find, theme::SURFACE);
        painter.fill(Rect::new(0, areas.find.bottom() - 1, areas.find.w, 1), theme::DIVIDER);
        find.field.paint(painter);
        let Some(document) = self.document.as_ref().filter(|_| find.needle.is_some()) else { return };
        let count = find.hits.len();
        let words = if count > 0 {
            tf!("{place} of {count}", place = locale().grouped(find.place() as u64), count = locale().grouped(count as u64))
        } else if find.is_over {
            String::from(tr("Not found"))
        } else {
            let done = self.desk.as_ref().map_or(0, |desk| desk.searched()) as u64 * 100;
            tf!("{percent} %", percent = done / document.strip.count().max(1) as u64)
        };
        let x = areas.find_field.right() + EDGE + FINDING.len() as i32 * (BUTTON + SPACE) + EDGE;
        painter.text_fitted(x, text_y(areas.find), &words, areas.find.right() - EDGE - x, theme::TEXT_MUTED, Weight::Regular);
    }

    fn paint_bar(&self, painter: &mut Painter<'_, '_>) {
        let bar = self.areas.bar;
        painter.fill(bar, theme::CHROME_INACTIVE);
        painter.fill(Rect::new(0, bar.y, bar.w, 1), theme::DIVIDER);
        let buttons = self.buttons();
        let end = buttons.iter().filter(|(.., rect)| rect.y > bar.y).map(|(.., rect)| rect.x).min().unwrap_or(bar.right());
        let hint = buttons.iter().find(|(command, ..)| self.hover == Spotted::Button(*command)).map(|(_, _, hint, _)| tr(hint));
        let (words, colour) = match (hint, &self.message, &self.link) {
            (Some(hint), ..) => (String::from(hint), theme::TEXT_MUTED),
            (_, Some(message), _) => (message.clone(), theme::TEXT),
            (_, _, Some(Way::Out(address))) => (address.clone(), theme::TEXT_MUTED),
            (_, _, Some(Way::To(target))) => {
                (tf!("To page {page}", page = locale().grouped(target.page as u64 + 1)), theme::TEXT_MUTED)
            }
            _ => self.about_the_page().map_or_else(|| (String::from(self.name()), theme::TEXT), |words| (words, theme::TEXT_MUTED)),
        };
        painter.text_fitted(EDGE, text_y(bar), &words, end - 2 * EDGE, colour, Weight::Regular);
    }

    /// What is to be said about the page that is in view, if anything is.
    fn about_the_page(&self) -> Option<String> {
        let document = self.document.as_ref()?;
        let page = document.current(self.areas.room);
        let kept = document.kept.iter().find(|kept| kept.wanted.0 == page)?;
        match kept.sheet.not_shown {
            0 if kept.coarse => Some(String::from(tr("At this size the page is not sharp."))),
            0 => None,
            1 => Some(String::from(tr("1 thing on this page could not be shown."))),
            count => Some(tf!("{count} things on this page could not be shown.", count = locale().grouped(count.into()))),
        }
    }
}

/// Words in the middle of the room, with a sign above them.
fn paint_words(painter: &mut Painter<'_, '_>, room: Rect, sign: Option<Icon>, words: &str, colour: Color) {
    let columns = ((room.w - 2 * EDGE) / CELL).clamp(1, COLUMNS);
    let lines = widgets::wrap(words, columns as usize);
    let mut y = room.y + (room.h - lines.len() as i32 * TEXT_LINE) / 2;
    if let Some(sign) = sign {
        let side = icons::HUGE as i32;
        painter.icon(sign, icons::HUGE, room.x + (room.w - side) / 2, y - side - 12, colour);
    }
    for line in &lines {
        painter.text(room.x + (room.w - font::text_width(line)) / 2, y, line, colour);
        y += TEXT_LINE;
    }
}
