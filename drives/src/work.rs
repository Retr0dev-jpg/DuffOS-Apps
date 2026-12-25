//! Work on a disk, on a thread of its own: the window goes on answering while it runs, and
//! shows how far it is.

use alloc::format;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_sdk::Error;
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font::Weight;
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::window::Poster;
use duffos_sdk::lang::{Say, shown, tr};
use duffos_sdk::sync::Mutex;
use duffos_sdk::thread::{self, JoinHandle};
use duffos_sdk::time;

use crate::picture::{self, LINE};

/// How far the bar goes, in steps that can be told apart on it.
pub const WHOLE: u32 = 1000;

/// How far something is, and whether it is to go on. `S` is what the steps are called.
pub struct Progress<S> {
    at: Mutex<(S, u32)>,
    may_stop: AtomicBool,
    wish: Mutex<Wish>,
    poster: Poster,
}

/// What the person and the thread have told each other. All of it is behind one lock: what
/// somebody is told when they are asked has to be so until they answer.
struct Wish {
    /// It is to stop.
    stop: bool,
    /// Somebody is being asked whether it is to stop, and it goes no further meanwhile: the
    /// answer is to be worth something.
    waits: bool,
    /// It has been told to go on, so the disk is written to.
    writes: bool,
}

/// How often a thread that waits for an answer looks for it.
const LOOK_MS: u64 = 50;

impl<S: Copy + PartialEq> Progress<S> {
    /// Whether it is to stop. While somebody is asked this waits. It is asked before anything
    /// is written, and again and again after that.
    pub fn is_to_stop(&self) -> bool {
        loop {
            {
                let mut wish = self.wish.lock();
                if wish.stop {
                    return true;
                }
                if !wish.waits {
                    wish.writes = true;
                    return false;
                }
            }
            let _ = time::sleep_ms(LOOK_MS);
        }
    }

    /// From here on it goes to its end.
    pub fn is_past_stopping(&self) {
        self.may_stop.store(false, Ordering::Release);
    }

    /// Tells the window what is being done, and how much of all there is to do is done, out of
    /// [`WHOLE`]. Nothing happens if that is what it knows.
    pub fn is_at(&self, step: S, done: u32) {
        if core::mem::replace(&mut *self.at.lock(), (step, done)) != (step, done) {
            self.tell();
        }
    }

    /// The window has something to show. If it has not looked for so long that there is no
    /// room for another word, it will find all of it when it does.
    fn tell(&self) {
        let _ = self.poster.post(0);
    }
}

/// How far a step is on a bar of which it has the part from `from` to `to`.
pub fn within((from, to): (u32, u32), done: u64, all: u64) -> u32 {
    from + (done as u128 * (to - from) as u128).checked_div(all as u128).unwrap_or(0) as u32
}

/// Work that is under way, and comes to a `T`.
pub struct Running<S, T> {
    progress: Arc<Progress<S>>,
    thread: JoinHandle<T>,
}

impl<S: Copy + PartialEq + Say + Send + 'static, T: Send + 'static> Running<S, T> {
    /// Begins `work` on a thread that is called `name`. The window of `poster` hears of every
    /// step, the first of which is `first`, and of the end.
    pub fn start(
        name: &str,
        poster: Poster,
        first: S,
        may_stop: bool,
        work: impl FnOnce(&Progress<S>) -> T + Send + 'static,
    ) -> Result<Self, Error> {
        let progress = Arc::new(Progress {
            at: Mutex::new((first, 0)),
            may_stop: AtomicBool::new(may_stop),
            wish: Mutex::new(Wish { stop: false, waits: false, writes: false }),
            poster,
        });
        let theirs = progress.clone();
        let thread = thread::spawn(name, move || {
            let result = work(&theirs);
            theirs.tell();
            result
        })?;
        Ok(Self { progress, thread })
    }

    /// Whether it can still be stopped without leaving more behind than was agreed to.
    pub fn may_stop(&self) -> bool {
        self.progress.may_stop.load(Ordering::Acquire) && !self.is_stopping()
    }

    pub fn is_stopping(&self) -> bool {
        self.progress.wish.lock().stop
    }

    pub fn stop(&self) {
        self.progress.wish.lock().stop = true;
    }

    /// From now on it waits before it writes the next piece, so that somebody can be asked.
    /// Says whether it has written anything: if not, it does not before [`Self::go_on`].
    pub fn wait(&self) -> bool {
        let mut wish = self.progress.wish.lock();
        wish.waits = true;
        wish.writes
    }

    pub fn go_on(&self) {
        self.progress.wish.lock().waits = false;
    }

    pub fn is_over(&self) -> bool {
        self.thread.is_finished()
    }

    /// Waits for the end, and says what came of it.
    pub fn end(self) -> T {
        self.thread.join()
    }

    /// Shows how far it is: a bar, what is being done, and what the person is to know
    /// meanwhile. `is_urgent` is for somebody who wants to close the window in the middle of
    /// it.
    pub fn paint(&self, painter: &mut Painter<'_, '_>, area: Rect, is_urgent: bool) {
        let (step, done) = *self.progress.at.lock();
        let bar = Rect::new(area.x, area.y + 8, area.w, 10);
        picture::progress(painter, bar, done, WHOLE);
        let says = if self.is_stopping() { tr("Stopping...").into() } else { format!("{}...", shown(&step)) };
        painter.text_fitted(area.x, bar.bottom() + 12, &says, area.w, theme::TEXT_MUTED, Weight::Regular);
        let y = bar.bottom() + 12 + 2 * LINE;
        painter.icon(Icon::Warning, icons::LARGE, area.x, y, theme::ACCENT);
        let x = area.x + icons::LARGE as i32 + 10;
        let line = Rect::new(x, y, area.right() - x, icons::LARGE as i32);
        let color = if is_urgent { theme::DANGER } else { theme::TEXT };
        painter.text_fitted(x, text_y(line), tr("Do not turn the computer off."), line.w, color, Weight::Bold);
        let rest = Rect::new(x, line.bottom() + 8, line.w, area.bottom() - line.bottom() - 8);
        let words = tr("You can go on working in other windows meanwhile.");
        picture::paragraph(painter, rest, words, theme::TEXT_MUTED);
    }
}
