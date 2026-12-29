//! Work with files that can take a while, for every program that does such work: copying,
//! moving, deleting, emptying the Recycle Bin.
//!
//! The work is done on a thread of its own, and the program goes on. If it takes longer than a
//! moment it gets a small window, which says what is done and how far it is, and has "Cancel".
//! A program begins with [`Work::start`], waits a moment for what is over at once
//! ([`Work::answer`]), and otherwise calls [`Work::follow`] now and then, hands over what
//! happens to the window ([`Work::handle`]) and asks again. What was stopped halfway is said by
//! whoever has begun it: the words are in [`crate::act`].
//!
//! How far something is, is counted where it reaches the disk (`duffos_explorer::progress`): the
//! code that copies and removes knows nothing of windows.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_explorer::progress::{By, Counted, Progress};
pub use duffos_explorer::progress::{Kind, Task};
use duffos_explorer::{Files, several, words};
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{CELL_H, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::Key;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Look, Touch};
use duffos_sdk::gui::window::{MouseButton, Poster, Spec, Window, WindowEvent};
use duffos_sdk::lang::{shown, tf, tr};
use duffos_sdk::sync::{Mutex, Receiver, channel};
use duffos_sdk::{test_line, thread, time};

use crate::act;
use crate::disk;

/// What the window of the program that has begun some work hears when it is over
/// ([`WindowEvent::Posted`]).
pub const OVER: u64 = 1;
/// How often a program looks after the work it has begun ([`Work::follow`]).
pub const FOLLOW_MS: u64 = 100;

/// The size of the client area.
const SIZE: (usize, usize) = (480, 170);
/// Blank space between the edge of the window and what is in it.
const INSET: i32 = 18;
/// Where the text begins, from the left edge: beside the picture.
const TEXT_LEFT: i32 = INSET + icons::LARGE as i32 + 12;
/// Height of a line of text.
const LINE: i32 = 20;
/// Height of the bar.
const BAR: i32 = 8;

/// What is done, in the words of the user.
pub fn heading(task: &Task) -> String {
    let called = several::called(&act::names_in(&task.things));
    let what = shown(&called);
    match task.kind {
        Kind::Copy => tf!("Copying {what}...", what = what),
        Kind::Move => tf!("Moving {what}...", what = what),
        Kind::Bin => tf!("Moving {what} to the Recycle Bin...", what = what),
        Kind::Delete => tf!("Deleting {what}...", what = what),
        Kind::EmptyBin => String::from(tr("Emptying the Recycle Bin...")),
        Kind::Rights => String::from(tr("Changing the rights...")),
        Kind::Count => String::from(tr("Counting...")),
    }
}

fn icon(kind: Kind) -> Icon {
    match kind {
        Kind::Copy | Kind::Move => Icon::Folder,
        Kind::Bin | Kind::Delete | Kind::EmptyBin => Icon::Bin,
        Kind::Rights => Icon::Key,
        Kind::Count => Icon::Search,
    }
}

/// What the thread and the window tell each other.
struct Shared {
    is_to_stop: AtomicBool,
    progress: Mutex<Progress>,
}

impl Shared {
    fn may_go_on(&self) -> bool {
        !self.is_to_stop.load(Ordering::Acquire)
    }
}

/// Work that was begun, and comes to a `T`. `F` are the files it is done with, which come back
/// with that.
pub struct Work<T, F> {
    heading: String,
    icon: Icon,
    shared: Arc<Shared>,
    result: Receiver<(T, F)>,
    /// When it was begun, or when the last question it had for an administrator was over.
    begun: u64,
    /// Since when it is only taking something away where it was.
    ending: Option<u64>,
    shows: Option<Shows>,
}

/// The window of it.
struct Shows {
    window: Rc<Window>,
    /// What it shows, and whether that is on its way to its end.
    progress: Progress,
    is_stopping: bool,
    /// The keyboard is on the button. Not from the beginning: whoever types while the window
    /// comes does not mean that button.
    focused: bool,
    hovered: bool,
    pressed: bool,
    stale: bool,
}

impl<T: Send + 'static, F: Files + Send + 'static> Work<T, F> {
    /// Begins to do `work` with `files`. It gets them, and is told whether to go on whenever it
    /// asks. The window of `poster` hears of its end by [`OVER`].
    pub fn start(
        task: &Task,
        mut files: F,
        poster: Poster,
        work: impl FnOnce(&mut dyn Files, &mut dyn FnMut() -> bool) -> T + Send + 'static,
    ) -> Self {
        let shared = Arc::new(Shared { is_to_stop: AtomicBool::new(false), progress: Mutex::new(Progress::new()) });
        let (tell, result) = channel();
        let (task, theirs) = (task.clone(), shared.clone());
        let (heading, icon) = (heading(&task), icon(task.kind));
        let job = move || {
            let go_on = || theirs.may_go_on();
            let note = |progress: &Progress| *theirs.progress.lock() = progress.clone();
            let done = work(&mut Counted::new(&mut files, &task, &go_on, &note), &mut || go_on());
            // If the program does not want to know it any more, there is nobody to tell.
            let _ = tell.send((done, files));
            let _ = poster.post(OVER);
        };
        // The thread is given its work once it is there. Without room for one the work is done
        // here, and is over when this returns.
        let (hand_over, to_do) = channel::<Box<dyn FnOnce() + Send>>();
        let sent = thread::spawn("work", move || {
            if let Some(job) = to_do.recv() {
                job();
            }
        });
        match sent {
            Ok(_) => {
                let _ = hand_over.send(Box::new(job));
            }
            Err(_) => job(),
        }
        Self { heading, icon, shared, result, begun: time::uptime_ms(), ending: None, shows: None }
    }

    /// What came of it, if it is over within so many milliseconds. It is handed out once, and
    /// the window goes with this value.
    pub fn answer(&mut self, milliseconds: u64) -> Option<(T, F)> {
        self.result.recv_for(milliseconds).ok()
    }

    /// Has it end as soon as it can without leaving anything half done.
    pub fn stop(&self) {
        if self.shared.may_go_on() {
            test_line!("work", "is to stop: {}", self.heading);
            self.shared.is_to_stop.store(true, Ordering::Release);
        }
    }

    pub fn was_stopped(&self) -> bool {
        !self.shared.may_go_on()
    }

    /// The window, if there is one.
    pub fn window(&self) -> Option<&Window> {
        self.shows.as_ref().map(|shows| &*shows.window)
    }

    /// Shows how far it is, in a window that is opened when it is time for one. `is_tool` says
    /// that the window goes with the main window of the program.
    pub fn follow(&mut self, is_tool: bool) {
        let now = time::uptime_ms();
        if disk::is_asking() {
            // Somebody has to answer first, and that does not count.
            self.begun = now;
            return;
        }
        let progress = self.shared.progress.lock().clone();
        self.ending = progress.is_ending.then(|| self.ending.unwrap_or(now));
        if self.shows.is_none() {
            if !progress.is_worth_a_window(now.saturating_sub(self.ending.unwrap_or(self.begun))) {
                return;
            }
            let title = self.heading.trim_end_matches('.');
            let mut spec = Spec::new(title, SIZE).min_size(SIZE);
            if is_tool {
                spec = spec.tool();
            }
            // Without room for one more it goes on without.
            let Ok(window) = Window::open_new(&spec) else {
                (self.begun, self.ending) = (now, None);
                return;
            };
            test_line!("work", "shows: {}", self.heading);
            self.shows = Some(Shows {
                window,
                progress: progress.clone(),
                is_stopping: false,
                focused: false,
                hovered: false,
                pressed: false,
                stale: true,
            });
        }
        let is_stopping = self.was_stopped();
        if let Some(shows) = &mut self.shows {
            shows.stale |= shows.progress != progress || shows.is_stopping != is_stopping;
            (shows.progress, shows.is_stopping) = (progress, is_stopping);
            if core::mem::take(&mut shows.stale) {
                shows.draw(&self.heading, self.icon);
            }
        }
    }

    /// Takes something that has happened to the window.
    pub fn handle(&mut self, event: WindowEvent) {
        let Some(shows) = &mut self.shows else { return };
        let mut stop = false;
        match event {
            WindowEvent::Close | WindowEvent::CloseRequest => stop = true,
            WindowEvent::Key(key) if key.pressed => match key.key {
                Key::Escape => stop = true,
                Key::Enter | Key::Character(' ') if shows.focused => stop = true,
                Key::Tab => shows.focused = true,
                _ => {}
            },
            WindowEvent::MouseMove { x, y } => shows.hovered = shows.button().contains(x, y),
            WindowEvent::MouseLeave => shows.hovered = false,
            WindowEvent::MouseDown { x, y, button: MouseButton::Left, .. } => {
                shows.hovered = shows.button().contains(x, y);
                shows.pressed = shows.hovered;
            }
            WindowEvent::MouseUp { x, y, button: MouseButton::Left } => {
                stop = core::mem::take(&mut shows.pressed) && shows.button().contains(x, y);
            }
            WindowEvent::Resized => {}
            _ => return,
        }
        shows.stale = true;
        if stop && !shows.progress.is_ending {
            self.stop();
        }
    }
}

impl Shows {
    fn button(&self) -> Rect {
        let (width, height) = self.window.size();
        let y = height as i32 - INSET - theme::CONTROL_HEIGHT;
        widgets::button_rects(&[tr("Cancel")], width as i32 - INSET, y)[0]
    }

    fn draw(&self, heading: &str, icon: Icon) {
        let button = self.button();
        self.window.draw(|canvas| {
            self.paint(canvas, heading, icon, button);
            canvas.bounds()
        });
    }

    fn paint(&self, canvas: &mut Canvas<'_>, heading: &str, icon: Icon, button: Rect) {
        let bounds = canvas.bounds();
        let progress = &self.progress;
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        let room = bounds.w - INSET - TEXT_LEFT;
        let line_y = |line: i32| INSET + line * LINE + (LINE - CELL_H as i32) / 2;
        painter.icon(icon, icons::LARGE, INSET, INSET, theme::ACCENT);
        painter.text_fitted(TEXT_LEFT, line_y(0), heading, room, theme::TEXT, Weight::Bold);
        let name = match (self.is_stopping, progress.is_ending) {
            (true, _) => tr("Stopping..."),
            (_, true) => tr("It has arrived, and is taken away where it was."),
            _ => &progress.name,
        };
        painter.text_fitted(TEXT_LEFT, line_y(1), name, room, theme::TEXT_MUTED, Weight::Regular);
        let bar = Rect::new(TEXT_LEFT, INSET + 2 * LINE + 8, room, BAR);
        painter.round(bar, BAR / 2, theme::DIVIDER);
        let filled = progress.part_of(bar.w as u32) as i32;
        if filled > 0 {
            painter.round(Rect::new(bar.x, bar.y, filled.max(BAR), BAR), BAR / 2, theme::ACCENT_MARK);
        }
        if progress.all > 0 {
            let done = progress.done.min(progress.all);
            let far = match progress.by {
                By::Bytes => tf!("{done} of {total}", done = words::size(done), total = words::size(progress.all)),
                By::Things => tf!("{done} of {total}", done = done, total = progress.all),
            };
            painter.text_fitted(TEXT_LEFT, bar.bottom() + 8, &far, room, theme::TEXT_MUTED, Weight::Regular);
        }
        let touch = Touch::new(self.hovered, self.pressed)
            .disabled(self.is_stopping || progress.is_ending)
            .focused(self.focused);
        widgets::button(&mut painter, button, tr("Cancel"), Look::Plain, touch);
    }
}
