//! Task Manager: the program behind the "Task Manager" window.
//!
//! Shows what runs: the programs, each with its window and the memory it
//! has, and the tasks of the kernel, with the share of the processor each
//! of them had during the last second, and how much the network has sent
//! and received since the system started. From here a program can be brought
//! to the front, and it can be ended: it is told to end, and if it has not
//! after a few seconds the system ends it; one that does not take what
//! happens to its window any more is ended at once.
//!
//! A program with a low priority only has the time of the processors that the others
//! leave. The list says which ones have, and their menu can change it, unless a program
//! has said itself that nobody waits for it. The menu opens with the right button of the
//! mouse or with Shift+F10.
//!
//! The Task Manager is a program like the others. What it shows, the
//! system tells it in one call ([`system::tasks`]), and the three things it
//! does are calls as well; all four are for the programs of the system.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::{Canvas, Corners, Rect};
use duffos_sdk::gui::font::{self, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::menu::MenuItem;
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Dialog, Look, Scrollbar, Touch};
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{english, locale, shown, t, tf, tr, tr_name};
use duffos_sdk::net::{self, words};
use duffos_sdk::process::Level;
use duffos_sdk::system::{self, Activity, Task, Tasks};
use duffos_sdk::{env, println, test_line, time};

// The size of the client area of a new window, and the smallest the
// program can work with.
duffos_sdk::program! {
    main: main,
    id: "taskmgr",
    name: "Task Manager",
    version: env!("CARGO_PKG_VERSION"),
    window: "600x440",
    window_min: "480x300",
    icon: "activity",
    // One window at most: asking for it again brings that one to the front.
    single: "yes",
}

/// How often the list is brought up to date.
const REFRESH_MS: u64 = 1000;
/// How soon after the window opened the list first says how the processor
/// is shared out: that takes two looks at the scheduler.
const FIRST_REFRESH_MS: u64 = 300;
/// A program that leaves what the user does to its window waiting for this
/// long is shown as not responding.
const NOT_RESPONDING_MS: u32 = 3000;

/// Blank space around the contents of the window.
const MARGIN: i32 = 16;
/// The four boxes at the top: processor, memory, threads and network.
const TILE_HEIGHT: i32 = 62;
/// How much higher they are if the one about the memory has a second line.
const SECOND_LINE: i32 = 17;
const TILE_GAP: i32 = 12;
/// How the width of the window is shared among the four boxes: the one
/// about the memory says the most.
const TILE_SHARES: [i32; 4] = [2, 3, 2, 2];
/// An arrow that points down, for what the network has received; the one
/// that points up is a picture of the system.
const ARROW_DOWN: &str = "tint line 32 14 32 50 6, line 32 50 18 36 6, line 32 50 46 36 6";
/// Height of the line that names the columns of the table.
const HEADING: i32 = 26;
/// Height of a row of the table.
const ROW: i32 = theme::ROW_HEIGHT;
/// Room below the table, for the buttons.
const FOOTER: i32 = 12 + theme::CONTROL_HEIGHT + MARGIN;
/// Room between two columns of the table, and less of it where the longest text
/// in a column is a rare one.
const COLUMN_GAP: i32 = 12;
const STATE_GAP: i32 = 8;
const SMALL_GAP: i32 = 4;
/// What stands between the picture of a program and its name.
const ICON_GAP: i32 = 8;
/// Where a name would have less room than this, the column that says whether a row
/// is a program goes: the names, and their order, say more.
const LEAST_NAME: i32 = 12 * font::CELL_W as i32;
/// What the list says of a program with a low priority, and the item that gives it one.
const LOW_PRIORITY: &str = t!("Low priority");
/// The longest amount of memory, and the largest share of the processor.
const LONGEST_MEMORY: &str = "123.4 MiB";
const LONGEST_SHARE: &str = "100.0 %";
/// Rows the table moves by for one notch of the mouse wheel.
const WHEEL_ROWS: isize = 3;

/// The items of the menu of a row.
const MENU_SWITCH: u16 = 1;
const MENU_END: u16 = 2;
const MENU_LOW: u16 = 3;
const MENU_NORMAL: u16 = 4;

/// What a task is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// On the processor, or waiting for its turn.
    Running,
    /// Waiting for something to happen.
    Waiting,
    /// A program that has left its window alone for seconds.
    NotResponding,
    /// A program that was told to end and has not yet.
    Ending,
    /// Over, and not cleaned up after yet.
    Ended,
}

impl State {
    const ALL: [Self; 5] = [Self::Running, Self::Waiting, Self::NotResponding, Self::Ending, Self::Ended];

    /// What it is called, in the language of the user.
    fn text(self) -> &'static str {
        tr(match self {
            State::Running => t!("Running"),
            State::Waiting => t!("Waiting"),
            State::NotResponding => t!("Not responding"),
            State::Ending => t!("Ending"),
            State::Ended => t!("Ended"),
        })
    }

    fn of(activity: Activity) -> Self {
        match activity {
            Activity::Running => State::Running,
            Activity::Waiting => State::Waiting,
            Activity::Ended => State::Ended,
        }
    }
}

/// The picture of what runs. A program that has drawn its own is asked for
/// the drawing once: afterwards the row it had (`before`) has it.
fn icon_of(task: &Task, before: &[Row]) -> Icon {
    if task.icon != system::OWN_PICTURE {
        return Icon::from_number(task.icon).unwrap_or(Icon::File);
    }
    let known = before
        .iter()
        .find(|row| row.program == task.program && matches!(row.icon, Icon::Drawn(_)))
        .map(|row| row.icon);
    known
        .or_else(|| {
            let drawing = system::program_icon(task.program?).ok()?;
            let icon = Icon::from_description(&drawing).ok()?;
            test_line!("taskmgr", "{} has a picture of its own", task.name);
            Some(icon)
        })
        .unwrap_or(Icon::Program)
}

/// A row of the table: a program, or a task of the system.
struct Row {
    /// The place of its task in the scheduler's list.
    slot: u32,
    /// The window of a program; a task of the system has none, and neither
    /// has a program that was started at the command prompt.
    window: Option<u32>,
    /// The number of a program; a task of the system has none.
    program: Option<u32>,
    icon: Icon,
    name: String,
    state: State,
    /// The share of the processor the task had, in tenths of a percent.
    share: u32,
    /// The memory a program has, in bytes.
    memory: u64,
    /// The program holds work that is not saved.
    unsaved: bool,
    /// The program has only what the others leave.
    low_priority: bool,
    /// It has said so itself, and the user cannot give it more.
    lowered_itself: bool,
}

impl Row {
    /// What tells this row from every other, also after the list changed.
    fn who(&self) -> Who {
        Who::of(self.program, self.slot)
    }

    /// Whether the row is a program, and not a task of the system.
    fn is_program(&self) -> bool {
        self.program.is_some()
    }

    /// What it does, in the language of the user. Whether a program with a low priority runs or
    /// waits is up to the others, so for such a one the priority is what there is to know, unless
    /// something is wrong.
    fn state_text(&self) -> &'static str {
        match self.state {
            State::Running | State::Waiting if self.low_priority => tr(LOW_PRIORITY),
            state => state.text(),
        }
    }
}

/// What tells a program or a task from every other. A program is told of under the place of the
/// first thread that it still has: that can change, and its number does not. A task of the system has
/// nothing but its place in the list of the scheduler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Who {
    Program(u32),
    Task(u32),
}

impl Who {
    fn of(program: Option<u32>, slot: u32) -> Self {
        program.map_or(Self::Task(slot), Self::Program)
    }
}

/// How much memory is moved to the disk, and how much there is room for, in MiB. Nothing without swap.
fn swap() -> Option<(u64, u64)> {
    let memory = system::memory();
    let mib = |bytes: u64| bytes >> 20;
    (memory.swap > 0).then(|| (mib(memory.swap - memory.swap_free), mib(memory.swap)))
}

/// The same in words: `Swap 153 of 255 MiB`, and `Swap 1.2 of 8.0 GiB` if the numbers would be too long for the
/// box.
fn swap_text((used, total): (u64, u64)) -> String {
    /// From so many MiB on there would be four digits.
    const LARGE: u64 = 1000;
    if total < LARGE {
        return tf!("Swap {used} of {total} MiB", used = used, total = total);
    }
    // To the nearest tenth: the partition is a page smaller than what it was made for.
    let gib = |mib: u64| locale().decimal((mib * 10 + 512) / 1024);
    tf!("Swap {used} of {total} GiB", used = gib(used), total = gib(total))
}

/// A number of bytes in the unit that suits it: `464 KiB`, `1.3 MiB`.
fn memory_text(bytes: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    if bytes < MIB {
        format!("{} KiB", bytes / 1024)
    } else {
        format!("{} MiB", locale().decimal(bytes * 10 / MIB))
    }
}

/// What a row of the table is called where it says what it is.
fn kind_text(program: bool) -> &'static str {
    if program { tr("Program") } else { tr("System") }
}

/// What the box about the network says where the system uses no adapter: in
/// English, for `tr`.
fn no_adapter(network: &net::Status) -> &'static str {
    if network.safe_mode {
        t!("off in safe mode")
    } else if network.has_failed() {
        t!("adapter not started")
    } else {
        t!("no adapter")
    }
}

/// Where the keyboard is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    List,
    SwitchTo,
    EndTask,
}

/// What the pointer can be over, and pressed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Nothing,
    Row(usize),
    Scroll,
    SwitchTo,
    EndTask,
}

/// Where the columns of the table are.
struct Columns {
    /// The left edge of the pictures, with the heading of the names above.
    icon: i32,
    /// The names: the left edge, and where they have to end.
    name: i32,
    name_end: i32,
    /// The left edge of what a row is, if there is room for it.
    kind: Option<i32>,
    /// The left edge of what a program does.
    state: i32,
    /// The right edges of the numbers.
    memory_right: i32,
    share_right: i32,
}

#[derive(PartialEq, Eq)]
enum Flow {
    Go,
    End,
}

struct TaskManager {
    window: Rc<Window>,
    size: (i32, i32),
    focused: bool,
    focus: Focus,
    hover: Part,
    /// What the left button went down on and is still held on.
    pressed: Part,
    rows: Vec<Row>,
    /// The row that is chosen.
    cursor: usize,
    /// The first row that shows.
    top: usize,
    scroll: Scrollbar,
    /// The number of the program a menu is open for.
    menu_for: Option<u32>,
    /// What ran at the last look, and when that was.
    before: Tasks,
    /// The share of the processor that each had between the last two looks, in tenths of a
    /// percent.
    shares: Vec<(Who, u32)>,
    /// The share of the processor that was in use, in tenths of a percent.
    busy: u32,
    /// How many threads all programs have together, and how many they can have.
    threads: (u32, u32),
    /// The network as it stood at the last look.
    network: net::Status,
    /// How much memory is moved to the disk, and how much there is room for, in MiB; nothing
    /// without swap.
    swap: Option<(u64, u64)>,
    stale: bool,
    /// What the tests were last told.
    told: String,
    /// What they were last told about the network.
    told_network: String,
    told_swap: Option<(u64, u64)>,
    told_threads: (u32, u32),
}

impl TaskManager {
    fn new(window: Rc<Window>) -> Self {
        let (width, height) = window.size();
        let mut this = Self {
            window,
            size: (width as i32, height as i32),
            focused: true,
            focus: Focus::List,
            hover: Part::Nothing,
            pressed: Part::Nothing,
            rows: Vec::new(),
            cursor: 0,
            top: 0,
            scroll: Scrollbar::new(true),
            menu_for: None,
            before: Tasks::default(),
            shares: Vec::new(),
            busy: 0,
            threads: system::threads(),
            network: net::status(),
            swap: swap(),
            stale: true,
            told: String::new(),
            told_network: String::new(),
            told_swap: None,
            told_threads: (0, 0),
        };
        if let Ok(now) = system::tasks() {
            this.list(&now.tasks);
            this.before = now;
        }
        this
    }

    // --- What runs ------------------------------------------------------------

    /// Asks the system what runs and works out how the processor was
    /// shared out since the last look.
    fn measure(&mut self) {
        let Ok(now) = system::tasks() else {
            return;
        };
        let elapsed = now.now.wrapping_sub(self.before.now).max(1);
        let mut idle = 0;
        self.shares.clear();
        for task in &now.tasks {
            // A task of the kernel can have the place of one that is over. One that
            // began in between has had all of its time since the last look.
            let who = Who::of(task.program, task.slot);
            let earlier = self
                .before
                .tasks
                .iter()
                .find(|old| {
                    Who::of(old.program, old.slot) == who
                        && (task.program.is_some() || old.name == task.name)
                        && old.cpu_time <= task.cpu_time
                })
                .map_or(0, |old| old.cpu_time);
            let used = (task.cpu_time - earlier).min(elapsed);
            let share = (used.saturating_mul(1000) / elapsed) as u32;
            if task.idle {
                idle = share;
            }
            self.shares.push((who, share));
        }
        self.busy = 1000 - idle.min(1000);
        self.list(&now.tasks);
        self.before = now;
        self.threads = system::threads();
        self.network = net::status();
        self.swap = swap();
    }

    /// Looks at what runs without measuring anything: for the moment after
    /// something was changed from here.
    fn look_again(&mut self) {
        if let Ok(now) = system::tasks() {
            self.list(&now.tasks);
            self.threads = system::threads();
        }
    }

    /// The share of the processor that a program or a task had at the last
    /// measuring.
    fn share_of(&self, who: Who) -> u32 {
        self.shares.iter().find(|(other, _)| *other == who).map_or(0, |(_, share)| *share)
    }

    /// Makes the rows of the table from what the system says runs: the
    /// programs in the order they were started in, then the tasks of the
    /// system.
    fn list(&mut self, tasks: &[Task]) {
        let chosen = self.rows.get(self.cursor).map(Row::who);
        let rows = tasks
            .iter()
            .map(|task| Row {
                slot: task.slot,
                window: task.window,
                program: task.program,
                icon: icon_of(task, &self.rows),
                name: task.name.clone(),
                state: if task.ending {
                    State::Ending
                } else if task.window.is_some() && task.unanswered_ms >= NOT_RESPONDING_MS {
                    State::NotResponding
                } else {
                    State::of(task.activity)
                },
                share: self.share_of(Who::of(task.program, task.slot)),
                memory: task.memory_bytes,
                unsaved: task.unsaved,
                low_priority: task.low_priority,
                lowered_itself: task.lowered_itself,
            })
            .collect();
        self.rows = rows;
        // The row that was chosen stays chosen wherever it is now; if it is
        // gone, the one that took its place is.
        if let Some(index) = chosen.and_then(|chosen| self.rows.iter().position(|row| row.who() == chosen)) {
            self.cursor = index;
        }
        self.cursor = self.cursor.min(self.rows.len().saturating_sub(1));
        // The keyboard cannot stay on a button that does nothing any more.
        match self.focus {
            Focus::SwitchTo if !self.can_switch() => self.focus = Focus::List,
            Focus::EndTask if !self.can_end() => self.focus = Focus::List,
            _ => {}
        }
        self.stale = true;
    }

    fn chosen(&self) -> Option<&Row> {
        self.rows.get(self.cursor)
    }

    /// Whether the chosen row is a program whose window can come to the
    /// front: any but this one.
    fn can_switch(&self) -> bool {
        self.chosen()
            .and_then(|row| row.window)
            .is_some_and(|window| window != self.window.id())
    }

    /// Whether the chosen row can be ended: a program that is not ending
    /// already. The tasks of the system stay.
    fn can_end(&self) -> bool {
        self.chosen().is_some_and(|row| row.is_program() && row.state != State::Ending)
    }

    // --- Layout -------------------------------------------------------------

    fn tile_rect(&self, index: i32) -> Rect {
        let gaps = TILE_GAP * (TILE_SHARES.len() as i32 - 1);
        let unit = (self.size.0 - 2 * MARGIN - gaps) / TILE_SHARES.iter().sum::<i32>();
        let before: i32 = TILE_SHARES.iter().take(index as usize).sum();
        let share = TILE_SHARES.get(index as usize).copied().unwrap_or(1);
        Rect::new(MARGIN + before * unit + index * TILE_GAP, MARGIN, share * unit, self.tile_height())
    }

    fn tile_height(&self) -> i32 {
        TILE_HEIGHT + if self.swap.is_some() { SECOND_LINE } else { 0 }
    }

    /// The table, with its line around it.
    fn table_rect(&self) -> Rect {
        let top = MARGIN + self.tile_height() + 12;
        Rect::new(
            MARGIN,
            top,
            self.size.0 - 2 * MARGIN,
            (self.size.1 - top - FOOTER).max(HEADING + ROW + 2),
        )
    }

    /// The part of the table the rows are in.
    fn body_rect(&self) -> Rect {
        let table = self.table_rect();
        Rect::new(table.x + 1, table.y + 1 + HEADING, table.w - 2, table.h - 2 - HEADING)
    }

    /// Rows that fit.
    fn visible_rows(&self) -> usize {
        (self.body_rect().h / ROW).max(1) as usize
    }

    fn row_rect(&self, row: usize) -> Rect {
        let body = self.body_rect();
        let bar = if self.scroll.needed() { theme::SCROLLBAR } else { 0 };
        Rect::new(body.x, body.y + (row as i32 - self.top as i32) * ROW, body.w - bar, ROW)
    }

    /// Where the columns are, in a window of the width it has now.
    fn columns(&self) -> Columns {
        let body = self.body_rect();
        let bar = if self.scroll.needed() { theme::SCROLLBAR } else { 0 };
        let share_right = body.right() - bar - 12;
        // Each is as wide as its longest word, in any language. What is left
        // over is for the names.
        let widest = |words: &[&str]| words.iter().map(|word| font::text_width(word)).max().unwrap_or(0);
        let memory_right = share_right - widest(&[tr("Processor"), LONGEST_SHARE]) - COLUMN_GAP;
        let memory = memory_right - widest(&[tr("Memory"), LONGEST_MEMORY]) - SMALL_GAP;
        let states = widest(&State::ALL.map(State::text)).max(widest(&[tr(LOW_PRIORITY)]));
        let state = memory - states - STATE_GAP;
        let kind = state - widest(&[tr("Kind"), kind_text(true), kind_text(false)]) - COLUMN_GAP;
        let icon = body.x + 10;
        let name = icon + icons::SMALL as i32 + ICON_GAP;
        let kind = Some(kind).filter(|kind| kind - 10 - name >= LEAST_NAME);
        Columns { icon, name, name_end: kind.unwrap_or(state) - 10, kind, state, memory_right, share_right }
    }

    fn end_rect(&self) -> Rect {
        let width = widgets::button_width(tr("End task"));
        Rect::new(
            self.size.0 - MARGIN - width,
            self.size.1 - MARGIN - theme::CONTROL_HEIGHT,
            width,
            theme::CONTROL_HEIGHT,
        )
    }

    fn switch_rect(&self) -> Rect {
        let width = widgets::button_width(tr("Switch to"));
        let end = self.end_rect();
        Rect::new(end.x - 8 - width, end.y, width, end.h)
    }

    fn part_at(&self, x: i32, y: i32) -> Part {
        if self.scroll.needed() && self.scroll.contains(x, y) {
            return Part::Scroll;
        }
        let body = self.body_rect();
        if body.contains(x, y) {
            let row = self.top + ((y - body.y) / ROW) as usize;
            if row < self.rows.len() && self.row_rect(row).contains(x, y) {
                return Part::Row(row);
            }
            return Part::Nothing;
        }
        if self.switch_rect().contains(x, y) {
            return Part::SwitchTo;
        }
        if self.end_rect().contains(x, y) {
            return Part::EndTask;
        }
        Part::Nothing
    }

    /// Brings the scroll bar of the table up to date.
    fn arrange(&mut self) {
        let visible = self.visible_rows();
        self.top = self.top.min(self.rows.len().saturating_sub(visible));
        let body = self.body_rect();
        self.scroll.set(
            Rect::new(body.right() - theme::SCROLLBAR, body.y, theme::SCROLLBAR, body.h),
            self.rows.len(),
            visible,
            self.top,
        );
    }

    /// Moves the table so that the chosen row shows.
    fn show_cursor(&mut self) {
        let visible = self.visible_rows();
        if self.cursor < self.top {
            self.top = self.cursor;
        } else if self.cursor >= self.top + visible {
            self.top = self.cursor + 1 - visible;
        }
    }

    // --- Painting -----------------------------------------------------------

    /// One of the boxes at the top: what it is about, how much of it there
    /// is, and, if `part` (in thousandths) is given, a bar that shows it.
    fn paint_tile(&self, painter: &mut Painter<'_, '_>, index: i32, label: &str, values: &[&str], part: Option<u64>) {
        let tile = self.tile_rect(index);
        painter.round(tile, theme::RADIUS_PANEL, theme::CHROME);
        painter.text_fitted(tile.x + 12, tile.y + 9, label, tile.w - 24, theme::TEXT_MUTED, Weight::Regular);
        for (row, value) in values.iter().enumerate() {
            let y = tile.y + 27 + row as i32 * SECOND_LINE;
            painter.text_fitted(tile.x + 12, y, value, tile.w - 24, theme::TEXT, Weight::Bold);
        }
        if let Some(part) = part {
            let track = Rect::new(tile.x + 12, tile.bottom() - 11, tile.w - 24, 4);
            painter.round(track, 2, theme::BORDER);
            let filled = (track.w as u64 * part.min(1000) / 1000) as i32;
            if filled > 0 {
                painter.round(Rect::new(track.x, track.y, filled.max(4), track.h), 2, theme::ACCENT_MARK);
            }
        }
    }

    /// The box about the network: what was sent, with an arrow up, and
    /// what was received, with an arrow down. In words where the computer
    /// has no adapter that works, or nobody has looked for one.
    fn paint_network(&self, painter: &mut Painter<'_, '_>, index: i32) {
        let tile = self.tile_rect(index);
        painter.round(tile, theme::RADIUS_PANEL, theme::CHROME);
        let room = tile.w - 24;
        painter.text_fitted(tile.x + 12, tile.y + 9, tr("Network"), room, theme::TEXT_MUTED, Weight::Regular);
        if self.network.state == net::State::NoAdapter {
            // In two lines where the box is too narrow for one.
            let lines = widgets::wrap(tr(no_adapter(&self.network)), (room / font::CELL_W as i32) as usize);
            for (row, line) in lines.iter().take(2).enumerate() {
                painter.text_fitted(tile.x + 12, tile.y + 27 + row as i32 * 16, line, room, theme::TEXT_MUTED, Weight::Regular);
            }
            return;
        }
        let side = icons::SMALL as i32;
        let down = Icon::from_description(ARROW_DOWN).unwrap_or(Icon::ChevronDown);
        let counters = self.network.counters;
        for (row, (arrow, bytes)) in [(Icon::Up, counters.sent_bytes), (down, counters.received_bytes)].into_iter().enumerate() {
            let y = tile.y + 26 + row as i32 * 17;
            painter.icon(arrow, icons::SMALL, tile.x + 12, y, theme::TEXT_MUTED);
            let amount = shown(&words::Amount(bytes)).to_string();
            painter.text_fitted(tile.x + 12 + side + 4, y, &amount, room - side - 4, theme::TEXT, Weight::Bold);
        }
    }

    fn paint(&self, canvas: &mut Canvas<'_>) {
        canvas.clear(theme::SURFACE.to_native());
        let mut painter = Painter::new(canvas);

        let busy = format!("{} %", (self.busy + 5) / 10);
        self.paint_tile(&mut painter, 0, tr("Processor"), &[&busy], Some(self.busy as u64));
        let info = system::info();
        let used = info.memory_bytes.saturating_sub(info.memory_free_bytes);
        let mib = |bytes: u64| bytes / (1024 * 1024);
        let memory = tf!("{used} of {total} MiB", used = mib(used), total = mib(info.memory_bytes));
        let swap = self.swap.map(swap_text);
        let values: Vec<&str> = [Some(memory.as_str()), swap.as_deref()].into_iter().flatten().collect();
        self.paint_tile(&mut painter, 1, tr("Memory"), &values, Some(used * 1000 / info.memory_bytes.max(1)));
        // A program that has eight of them takes eight of the places there are.
        let (count, most) = self.threads;
        let threads = tf!("{count} of {most}", count = count, most = most);
        self.paint_tile(&mut painter, 2, tr("Threads"), &[&threads], Some(u64::from(count) * 1000 / u64::from(most.max(1))));
        self.paint_network(&mut painter, 3);

        let table = self.table_rect();
        let on_list = self.focused && self.focus == Focus::List;
        let line = if on_list { theme::ACCENT_MARK } else { theme::BORDER };
        painter.panel(table, theme::RADIUS_CONTROL, theme::SURFACE, line);
        let heading = Rect::new(table.x + 1, table.y + 1, table.w - 2, HEADING);
        painter.round_corners(heading, theme::RADIUS_CONTROL - 1, theme::CHROME, Corners::TOP);
        painter.fill(Rect::new(heading.x, heading.bottom() - 1, heading.w, 1), theme::DIVIDER);
        let columns = self.columns();
        for (x, name) in [(Some(columns.icon), tr("Name")), (columns.kind, tr("Kind")), (Some(columns.state), tr("State"))] {
            if let Some(x) = x {
                painter.text(x, text_y(heading), name, theme::TEXT_MUTED);
            }
        }
        for (right, name) in [(columns.memory_right, tr("Memory")), (columns.share_right, tr("Processor"))] {
            painter.text(right - font::text_width(name), text_y(heading), name, theme::TEXT_MUTED);
        }

        let side = icons::SMALL as i32;
        for index in self.top..(self.top + self.visible_rows()).min(self.rows.len()) {
            let row = &self.rows[index];
            let area = self.row_rect(index);
            if index == self.cursor {
                painter.round(area.inset(2), theme::RADIUS_CONTROL, theme::SELECTION);
            } else if self.hover == Part::Row(index) {
                painter.round(area.inset(2), theme::RADIUS_CONTROL, theme::HOVER);
            }
            let program = row.is_program();
            let tint = if program { theme::TEXT } else { theme::TEXT_MUTED };
            painter.icon(row.icon, icons::SMALL, columns.icon, area.y + (area.h - side) / 2, tint);
            // A window has its title in the language it is in. The name of a
            // program without one is the English one in its file.
            let name = if program && row.window.is_none() { tr_name(&row.name) } else { &row.name };
            let room = columns.name_end - columns.name;
            painter.text_fitted(columns.name, text_y(area), name, room, theme::TEXT, Weight::Regular);
            if let Some(kind) = columns.kind {
                painter.text(kind, text_y(area), kind_text(program), theme::TEXT_MUTED);
            }
            let color = match row.state {
                State::NotResponding => theme::DANGER,
                State::Running if !row.low_priority => theme::TEXT,
                _ => theme::TEXT_MUTED,
            };
            painter.text(columns.state, text_y(area), row.state_text(), color);
            // The tasks of the system are the kernel: what they have is
            // not counted for each of them.
            if program {
                let memory = memory_text(row.memory);
                painter.text(columns.memory_right - font::text_width(&memory), text_y(area), &memory, theme::TEXT);
            }
            let share = format!("{} %", locale().decimal(row.share.into()));
            painter.text(columns.share_right - font::text_width(&share), text_y(area), &share, theme::TEXT);
        }
        if self.scroll.needed() {
            self.scroll.paint(&mut painter, self.hover == Part::Scroll);
        }

        let switch = self.switch_rect();
        let end = self.end_rect();
        let programs = self.rows.iter().filter(|row| row.is_program()).count();
        let system = self.rows.len() - programs;
        let programs = match programs {
            1 => String::from(tr("1 program")),
            count => tf!("{count} programs", count = count),
        };
        let system = match system {
            1 => String::from(tr("1 system task")),
            count => tf!("{count} system tasks", count = count),
        };
        // Where there is no room for both, the programs are what matters.
        let room = switch.x - 12 - MARGIN;
        let both = format!("{programs}, {system}");
        let summary = if font::text_width(&both) <= room { &both } else { &programs };
        painter.text_fitted(MARGIN, text_y(switch), summary, room, theme::TEXT_MUTED, Weight::Regular);
        let touch = Touch::new(self.hover == Part::SwitchTo, self.pressed == Part::SwitchTo)
            .disabled(!self.can_switch())
            .focused(self.focused && self.focus == Focus::SwitchTo);
        widgets::button(&mut painter, switch, tr("Switch to"), Look::Plain, touch);
        let touch = Touch::new(self.hover == Part::EndTask, self.pressed == Part::EndTask)
            .disabled(!self.can_end())
            .focused(self.focused && self.focus == Focus::EndTask);
        widgets::button(&mut painter, end, tr("End task"), Look::Plain, touch);
    }

    /// Draws the window again if something changed.
    fn refresh(&mut self) {
        if !self.stale {
            return;
        }
        self.stale = false;
        self.arrange();
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
        if env::is_test() {
            // What stays the same from one look to the next: who is there,
            // and what is wrong with them, but not who has the processor.
            let name = |row: &Row| {
                let window = match row.window {
                    Some(window) => format!("window {window}"),
                    None if row.is_program() => String::from("no window"),
                    None => return row.name.clone(),
                };
                let state = match row.state {
                    State::NotResponding if row.window.is_some() => ", not responding",
                    State::Ending => ", ending",
                    _ => "",
                };
                let priority = if row.low_priority { ", low priority" } else { "" };
                format!("{} ({window}{state}{priority})", row.name)
            };
            let names = |program: bool| -> String {
                let names: Vec<String> =
                    self.rows.iter().filter(|row| row.is_program() == program).map(name).collect();
                names.join(", ")
            };
            // Every program has memory, and the table says how much.
            let programs = self.rows.iter().filter(|row| row.is_program()).count();
            let with_memory = self.rows.iter().filter(|row| row.is_program() && row.memory > 0).count();
            let told = format!(
                "programs: {}; system: {}; on {}; keyboard on {:?}; memory shown for {with_memory} of {programs}",
                names(true),
                names(false),
                self.chosen().map_or(String::from("nothing"), name),
                self.focus
            );
            if told != self.told {
                test_line!("taskmgr", "{told}");
                self.told = told;
            }
            // The box about the network, whenever it shows other amounts.
            let network = match self.network.state {
                net::State::NoAdapter => String::from(english(no_adapter(&self.network))),
                state => format!(
                    "{}, sent {}, received {}",
                    state.words(),
                    words::Amount(self.network.counters.sent_bytes),
                    words::Amount(self.network.counters.received_bytes)
                ),
            };
            if self.swap != self.told_swap
                && let Some((used, total)) = self.swap
            {
                test_line!("taskmgr", "swap: {used} of {total} MiB");
                self.told_swap = self.swap;
            }
            if self.threads != self.told_threads {
                let (count, most) = self.threads;
                test_line!("taskmgr", "threads: {count} of {most} for {programs} programs");
                self.told_threads = self.threads;
            }
            if network != self.told_network {
                test_line!("taskmgr", "network: {network}");
                self.told_network = network;
            }
        }
    }

    // --- Doing things ---------------------------------------------------------

    /// Brings the window of the chosen program to the front.
    fn switch_to(&mut self) {
        if self.can_switch()
            && let Some(window) = self.chosen().and_then(|row| row.window)
        {
            let _ = system::raise_window(window);
        }
    }

    /// Ends the chosen program.
    fn end_task(&mut self) {
        if !self.can_end() {
            return;
        }
        if let Some(program) = self.chosen().and_then(|row| row.program) {
            self.end_program(program);
        }
    }

    /// The row of a program, if it still runs.
    fn row_of(&self, program: u32) -> Option<&Row> {
        self.rows.iter().find(|row| row.program == Some(program))
    }

    /// Ends a program, after asking if work would be lost. One without a window has none
    /// that the system knows of.
    fn end_program(&mut self, program: u32) {
        let Some(row) = self.row_of(program) else {
            return;
        };
        if row.state == State::Ending {
            return;
        }
        if row.unsaved {
            // Without the mark for unsaved work some programs put in front
            // of their titles: the sentence says it.
            let text = tf!(
                "\"{name}\" holds work that is not saved. If the program is ended now, that work is lost.",
                name = row.name.trim_start_matches('*')
            );
            let mut dialog = Dialog::confirm(tr("End task"), &text, &[tr("End task"), tr("Cancel")]).warning();
            self.arrange();
            let own = self.window.clone();
            let answer = dialog.run(&own, &mut |canvas| self.paint(canvas));
            self.hover = Part::Nothing;
            self.pressed = Part::Nothing;
            self.scroll.release();
            self.stale = true;
            if answer != 0 {
                return;
            }
        }
        // The system tells the program to end, and ends it if it has not a
        // few seconds later; one that does not answer, or has no window, is
        // ended at once.
        let _ = system::end_program(program);
        self.look_again();
    }

    /// Says how urgent a program is from here on. It may have ended meanwhile; the list
    /// says so then.
    fn set_level(&mut self, program: u32, level: Level) {
        let _ = system::set_program_level(program, level);
        self.look_again();
    }

    // --- Keyboard and mouse ---------------------------------------------------

    fn step_focus(&mut self, forward: bool) {
        let mut stops = vec![Focus::List];
        if self.can_switch() {
            stops.push(Focus::SwitchTo);
        }
        if self.can_end() {
            stops.push(Focus::EndTask);
        }
        let at = stops.iter().position(|stop| *stop == self.focus).unwrap_or(0);
        let next = if forward { (at + 1) % stops.len() } else { (at + stops.len() - 1) % stops.len() };
        self.focus = stops[next];
        self.stale = true;
    }

    fn key(&mut self, key: KeyEvent) {
        let activate = matches!(key.key, Key::Enter | Key::Character(' '));
        match (self.focus, key.key) {
            (_, Key::Tab) => self.step_focus(!key.modifiers.shift),
            (_, Key::Delete) => self.end_task(),
            (Focus::List, Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End) => {
                let last = self.rows.len().saturating_sub(1);
                let page = self.visible_rows();
                self.cursor = match key.key {
                    Key::Up => self.cursor.saturating_sub(1),
                    Key::Down => (self.cursor + 1).min(last),
                    Key::PageUp => self.cursor.saturating_sub(page),
                    Key::PageDown => (self.cursor + page).min(last),
                    Key::Home => 0,
                    _ => last,
                };
                self.show_cursor();
                self.stale = true;
            }
            (Focus::List, Key::Enter) => self.switch_to(),
            (_, Key::Function(10)) if key.modifiers.shift => self.open_menu_by_key(),
            (Focus::SwitchTo, _) if activate => self.switch_to(),
            (Focus::EndTask, _) if activate => self.end_task(),
            _ => {}
        }
    }

    fn scroll_to(&mut self, top: usize) {
        let last = self.rows.len().saturating_sub(self.visible_rows());
        let top = top.min(last);
        if top != self.top {
            self.top = top;
            self.stale = true;
        }
    }

    fn mouse_down(&mut self, x: i32, y: i32, button: MouseButton, clicks: u8) {
        let part = self.part_at(x, y);
        match button {
            MouseButton::Left => {
                self.pressed = part;
                self.stale = true;
                match part {
                    Part::Row(row) => {
                        self.focus = Focus::List;
                        self.cursor = row;
                        if clicks == 2 {
                            self.switch_to();
                        }
                    }
                    Part::Scroll => {
                        if let Some(top) = self.scroll.press(x, y) {
                            self.scroll_to(top);
                        }
                    }
                    Part::SwitchTo => {
                        if self.can_switch() {
                            self.focus = Focus::SwitchTo;
                        }
                    }
                    Part::EndTask => {
                        if self.can_end() {
                            self.focus = Focus::EndTask;
                        }
                    }
                    Part::Nothing => {}
                }
            }
            MouseButton::Right => {
                let Part::Row(row) = part else {
                    return;
                };
                self.focus = Focus::List;
                self.cursor = row;
                self.stale = true;
                self.open_menu(x, y);
            }
            MouseButton::Middle => {}
        }
    }

    /// Opens the menu of the chosen row. The tasks of the system have none: there is nothing to
    /// choose from.
    fn open_menu(&mut self, x: i32, y: i32) {
        let Some(&Row { program: Some(program), low_priority, lowered_itself, .. }) = self.chosen() else {
            return;
        };
        self.menu_for = Some(program);
        // The one that holds has a tick.
        let priority = |id: u16, label: &str, holds: bool| {
            let item = MenuItem::new(id, label);
            if holds { item.icon(Icon::Check) } else { item }
        };
        let normal = if lowered_itself {
            // It would stay as it is, and nobody would know why.
            priority(MENU_NORMAL, tr("Normal priority (the program itself wants a low one)"), false).enabled(false)
        } else {
            priority(MENU_NORMAL, tr("Normal priority"), !low_priority)
        };
        let items = vec![
            MenuItem::new(MENU_SWITCH, tr("Switch to")).enabled(self.can_switch()),
            MenuItem::new(MENU_END, tr("End task")).shortcut("Delete").enabled(self.can_end()),
            MenuItem::separator(),
            priority(MENU_LOW, tr(LOW_PRIORITY), low_priority),
            normal,
        ];
        self.window.popup_menu(x, y, items);
    }

    /// The same without the mouse: below the name of the chosen row.
    fn open_menu_by_key(&mut self) {
        self.focus = Focus::List;
        self.show_cursor();
        self.arrange();
        self.stale = true;
        let row = self.row_rect(self.cursor);
        self.open_menu(self.columns().name, row.bottom());
    }

    fn mouse_move(&mut self, x: i32, y: i32) {
        if self.scroll.dragging() {
            if let Some(top) = self.scroll.drag(x, y) {
                self.scroll_to(top);
            }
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
        self.scroll.release();
        self.stale = true;
        match (pressed, self.part_at(x, y)) {
            (Part::SwitchTo, Part::SwitchTo) => self.switch_to(),
            (Part::EndTask, Part::EndTask) => self.end_task(),
            _ => {}
        }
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
                if focused {
                    // Whatever was started or ended while the user was
                    // elsewhere is in the list before the next key arrives.
                    self.look_again();
                }
            }
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::Key(_) => {}
            WindowEvent::MouseDown { x, y, button, clicks, .. } => self.mouse_down(x, y, button, clicks),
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
            WindowEvent::Wheel { x, y, delta } => {
                if self.table_rect().contains(x, y) {
                    self.scroll_to(self.top.saturating_add_signed(delta as isize * WHEEL_ROWS));
                }
            }
            // Nothing that is carried is taken here: the system shows that
            // by itself, as long as the window says nothing else.
            WindowEvent::DragOver { .. } | WindowEvent::DragLeave | WindowEvent::Drop { .. } | WindowEvent::DragEnd { .. } => {}
            WindowEvent::Menu(choice) => {
                // The menu was for one program, whatever is chosen by now.
                let Some(program) = self.menu_for.take() else {
                    return Flow::Go;
                };
                match choice {
                    Some(MENU_SWITCH) => {
                        let window = self.row_of(program).and_then(|row| row.window);
                        if let Some(window) = window.filter(|window| *window != self.window.id()) {
                            let _ = system::raise_window(window);
                        }
                    }
                    Some(MENU_END) => self.end_program(program),
                    Some(MENU_LOW) => self.set_level(program, Level::Background),
                    Some(MENU_NORMAL) => self.set_level(program, Level::Normal),
                    _ => {}
                }
            }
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
/// closed. The list is brought up to date once a second.
fn run(window: Rc<Window>) {
    let mut manager = TaskManager::new(window);
    let mut next = time::uptime_ms() + FIRST_REFRESH_MS;
    loop {
        manager.refresh();
        let now = time::uptime_ms();
        if now >= next {
            manager.measure();
            next = now + REFRESH_MS;
            continue;
        }
        let Some(mut event) = manager.window.next_event_timeout(next - now) else {
            continue;
        };
        // Everything that has piled up, before the window is drawn again.
        loop {
            if manager.handle(event) == Flow::End {
                return;
            }
            match manager.window.poll_event() {
                Some(next) => event = next,
                None => break,
            }
        }
    }
}

/// Where the program begins: with its window.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("{}", tr("The Task Manager shows itself in a window, and the system has given it none."));
        return 1;
    };
    run(window);
    0
}
