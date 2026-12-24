//! Player: plays music, one file of a folder after the other.
//!
//! ```text
//! Space           stop for a while, go on         Up, Down   go through the list
//! Left, Right     five seconds back, forward      Enter      play what the mark is on
//! Ctrl+Left       the song before                 +, -       louder, softer
//! Ctrl+Right      the next song                   R          again from the beginning
//! Ctrl+O          open another file               F10        the menu
//! ```
//!
//! Keyboards that have keys for music work whatever window is in front.
//!
//! The window never waits for a file: a thread of its own opens and reads them (`sound.rs`),
//! another one the covers (`cover.rs`). This one says what the user wants, and shows what the
//! others have left for it. What is played and when is decided in the crate `duffos-player`,
//! and the files are read in `duffos-media`, both with their tests. `paint.rs` draws.

#![no_std]
#![no_main]

extern crate alloc;

mod cover;
mod paint;
mod sound;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_player::list::Repeat;
use duffos_player::player::{Now, Wrong};
use duffos_player::{Info, time as clock};
use duffos_sdk::drag::{self, Carried, Effect};
use duffos_sdk::files::{self as fs, path};
use duffos_sdk::gui::canvas::Canvas;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::menu::MenuItem;
use duffos_sdk::gui::widgets::{self, Scrollbar, Slider, stepped};
use duffos_sdk::gui::window::{Media, MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{shown, tf, tr};
use duffos_sdk::registry::{self, Value};
use duffos_sdk::{env, println, test_line, time};

use sound::{Order, Seen, Sound, Why};

duffos_sdk::program! {
    main: main,
    id: "player",
    name: "Player",
    version: env!("CARGO_PKG_VERSION"),
    window: "560x420",
    window_min: "380x300",
    icon: "#6A50B0 block 4 4 56 56 12; #FFFFFF disc 22 44 7, disc 42 39 7, line 27 44 27 19 5, line 47 39 47 14 5, line 27 19 47 14 8",
    single: "yes",
    opens: "wav, flac, mp3, ogg, oga",
    about: "Plays music: WAV, FLAC, MP3 and Ogg Vorbis.",
}

/// Where the first file is looked for.
const FOLDER: &str = "/Home/Music";
/// What is kept from one time to the next.
const VOLUME_KEY: &str = "apps/player/volume";
const REPEAT_KEY: &str = "apps/player/repeat";

/// How far the arrows go in a song, in milliseconds.
const SKIP_MS: u64 = 5_000;
/// How much louder or softer a step makes it.
const LOUDER: u64 = 5;
/// How often the window looks how far the song is, and how often while it waits for an
/// answer.
const LOOK_MS: u64 = 200;
const WAIT_MS: u64 = 50;
/// So long nothing is said about a file that is being opened. Most are there by then.
const SOON_MS: u64 = 250;
/// How many rows one notch of the wheel moves the list.
const WHEEL_ROWS: i64 = 3;

// --- What can be done ----------------------------------------------------------------

/// The buttons, and the items of the menu.
const OPEN: u16 = 1;
const PREVIOUS: u16 = 2;
const PLAY: u16 = 3;
const NEXT: u16 = 4;
const REPEAT: u16 = 5;
const PLAY_THIS: u16 = 6;

/// Something in the window that the pointer can be over.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Nothing,
    Button(u16),
    /// The place in the song.
    Place,
    Volume,
    /// A row of the list.
    Row(usize),
    /// The list where nothing is.
    List,
    Scrollbar,
}

struct Front {
    window: Rc<Window>,
    size: (i32, i32),
    sound: Sound,
    seen: Seen,
    /// How many orders were given.
    given: u64,
    /// The order that began to open a file, as long as it is not followed, and when that was;
    /// and whether the window says that it takes a while.
    opening: Option<(u64, u64)>,
    says_opening: bool,
    /// The place in the song that is wanted, and the order for it, as long as that is not
    /// followed.
    sought: Option<(u64, u64)>,
    volume: u8,
    repeat: Repeat,
    place: Slider,
    /// Where the knob in the song was when it was taken.
    taken_at: u64,
    level: Slider,
    /// The row that the mark is on, and the first row that is seen.
    chosen: usize,
    top: usize,
    scrollbar: Scrollbar,
    hover: Target,
    pressed: Option<Target>,
    /// Whether what is carried over the window would be played.
    takes: Option<bool>,
    has_focus: bool,
    stale: bool,
    /// What the strip with the place in the song shows.
    strip: String,
    /// The window is closed.
    ended: bool,
    told: Told,
}

/// What the tests were told last.
#[derive(Default, PartialEq)]
struct Told {
    song: String,
    list: String,
    wrong: String,
    how: String,
}

/// How long a song is, in milliseconds.
fn length(info: &Info) -> Option<u64> {
    info.frames.map(|frames| (u128::from(frames) * 1000 / u128::from(info.rate)) as u64)
}

impl Front {
    fn new(window: Rc<Window>, sound: Sound, volume: u8, repeat: Repeat) -> Self {
        let (width, height) = window.size();
        let seen = sound.seen();
        Self {
            window,
            size: (width as i32, height as i32),
            sound,
            seen,
            given: 0,
            opening: None,
            says_opening: false,
            sought: None,
            volume,
            repeat,
            place: Slider::new(),
            taken_at: 0,
            level: Slider::new(),
            chosen: 0,
            top: 0,
            scrollbar: Scrollbar::new(true),
            hover: Target::Nothing,
            pressed: None,
            takes: None,
            has_focus: true,
            stale: true,
            strip: String::new(),
            ended: false,
            told: Told::default(),
        }
    }

    // --- The thread that plays -------------------------------------------------------

    fn tell(&mut self, order: Order) {
        self.given += 1;
        if order.calls_off() {
            self.opening = Some((self.given, time::uptime_ms()));
            self.sought = None;
        }
        if let Order::Seek(_, ms) = order {
            self.sought = Some((self.given, ms));
        }
        self.sound.tell(order);
        self.stale = true;
    }

    /// Takes over what the thread has left.
    fn look(&mut self) {
        let seen = self.sound.seen();
        self.opening = self.opening.filter(|&(order, _)| order > seen.orders);
        self.sought = self.sought.filter(|&(order, _)| order > seen.orders);
        let old = core::mem::replace(&mut self.seen, seen);
        self.stale |= !old.shown.is_same_but_time(&self.seen.shown)
            || old.orders != self.seen.orders
            || old.is_heard != self.seen.is_heard
            || old.covers.len() != self.seen.covers.len()
            || old.covers.iter().zip(&self.seen.covers).any(|(old, new)| old.path != new.path)
            || old.list != self.seen.list
            || (self.says_opening && old.opening != self.seen.opening);
        let is_slow = self.is_opening();
        if core::mem::replace(&mut self.says_opening, is_slow) != is_slow {
            self.stale = true;
            if is_slow {
                test_line!("player", "the opening takes long, and the window says so");
            }
        }
        // The mark goes with the song. If the user has put it on another file, it stays there
        // for as long as that is in the list.
        let marked = old.list.path(self.chosen);
        let is_moved = old.list.current().is_some_and(|current| current != self.chosen);
        let kept = marked.filter(|_| is_moved).and_then(|file| self.seen.list.find(file));
        let row = kept.or(self.seen.list.current()).unwrap_or(self.chosen);
        if row != self.chosen || self.seen.list.path(row) != marked {
            self.choose(row);
        }
    }

    /// How long the window can wait for an event.
    fn rest(&self) -> Option<u64> {
        if self.opening.is_some() || self.sought.is_some() {
            return Some(WAIT_MS);
        }
        (self.seen.shown.now == Now::Playing).then_some(LOOK_MS)
    }

    /// Whether a file takes so long to be opened that the user should know why nothing is
    /// heard.
    fn is_opening(&self) -> bool {
        self.opening.is_some_and(|(_, since)| time::uptime_ms() - since >= SOON_MS)
    }

    /// The place in the song that is shown: the one that is wanted counts already.
    fn place_ms(&self) -> u64 {
        self.sought.map_or(self.seen.shown.ms, |(_, ms)| ms)
    }

    /// How long the song is, if that is known. Of one that is being opened it is not.
    fn length_ms(&self) -> Option<u64> {
        self.seen.shown.info.as_ref().filter(|_| !self.says_opening).and_then(length)
    }

    // --- What the user does ----------------------------------------------------------

    fn can(&self, command: u16) -> bool {
        match command {
            PLAY => !self.seen.list.is_empty(),
            PREVIOUS => self.seen.list.current().is_some(),
            NEXT => self.seen.list.next().is_some(),
            PLAY_THIS => self.chosen < self.seen.list.len(),
            _ => true,
        }
    }

    fn command(&mut self, command: u16) {
        if !self.can(command) {
            return;
        }
        match command {
            OPEN => self.pick(),
            PREVIOUS => self.tell(Order::Previous),
            PLAY => self.tell(Order::Toggle),
            NEXT => self.tell(Order::Next),
            REPEAT => {
                self.repeat = self.repeat.next();
                self.tell(Order::Repeat(self.repeat));
            }
            PLAY_THIS => {
                if let Some(file) = self.seen.list.path(self.chosen).map(String::from) {
                    self.tell(Order::Play(file));
                }
            }
            _ => {}
        }
    }

    fn pick(&mut self) {
        let folder = String::from(match &self.seen.shown.path {
            Some(file) => path::parent(file),
            None if fs::metadata(FOLDER).is_ok() => FOLDER,
            None => path::ROOT,
        });
        let window = self.window.clone();
        let picked = widgets::pick_file(&window, &mut |canvas| self.paint_behind(canvas), false, &folder, "");
        // The window can have got another size meanwhile, and only the question has heard
        // of it.
        self.resized();
        (self.hover, self.pressed, self.takes) = (Target::Nothing, None, None);
        if let Some(file) = picked {
            self.tell(Order::Open(file));
        }
    }

    /// Draws what is behind a question.
    fn paint_behind(&mut self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        self.size = (bounds.w, bounds.h);
        self.look();
        self.arrange();
        self.paint(canvas);
    }

    /// Goes on, or back, from the place that is heard.
    fn skip(&mut self, forward: bool) {
        let Some(length) = self.length_ms() else { return };
        let place = self.place_ms();
        self.seek(if forward { place.saturating_add(SKIP_MS).min(length) } else { place.saturating_sub(SKIP_MS) });
    }

    /// Goes to a place in the song that shows. While another one is being opened there is
    /// none: it would be a place in that one.
    fn seek(&mut self, ms: u64) {
        if self.opening.is_none()
            && let Some(file) = self.seen.shown.path.clone()
        {
            self.tell(Order::Seek(file, ms));
        }
    }

    fn set_volume(&mut self, volume: u64) {
        self.volume = volume.min(100) as u8;
        self.tell(Order::Level(self.volume));
    }

    fn louder(&mut self, steps: i64) {
        self.set_volume(stepped(self.volume.into(), 100, LOUDER, steps));
    }

    /// Puts the mark on a row, and has it seen.
    fn choose(&mut self, row: usize) {
        self.chosen = row.min(self.seen.list.len().saturating_sub(1));
        let rows = self.layout().rows;
        self.top = self.top.clamp((self.chosen + 1).saturating_sub(rows), self.chosen);
        self.stale = true;
    }

    fn scroll(&mut self, rows: i64) {
        self.top = self.top.saturating_add_signed(rows as isize);
        self.stale = true;
    }

    fn menu(&self) -> Vec<MenuItem> {
        let item = |command: u16, label: &str, key: &str| MenuItem::new(command, label).shortcut(key).enabled(self.can(command));
        let play = if self.seen.shown.now == Now::Playing { tr("Pause") } else { tr("Play") };
        Vec::from([
            item(PLAY_THIS, tr("Play this file"), "Enter"),
            item(OPEN, tr("Open..."), "Ctrl+O"),
            MenuItem::separator(),
            item(PLAY, play, "Space"),
            item(PREVIOUS, tr("Previous"), "Ctrl+Left"),
            item(NEXT, tr("Next"), "Ctrl+Right"),
            item(REPEAT, self.repeat_words(), "R"),
        ])
    }

    /// What the button for it does, in words.
    fn repeat_words(&self) -> &'static str {
        match self.repeat {
            Repeat::Off => tr("Repeat all of them"),
            Repeat::All => tr("Repeat this file"),
            Repeat::One => tr("Repeat nothing"),
        }
    }

    fn key(&mut self, key: KeyEvent) {
        let held = key.modifiers;
        let page = self.layout().rows.max(1);
        match key.key {
            Key::Character('o') if held.ctrl && !held.alt => self.command(OPEN),
            Key::Left if held.ctrl => self.command(PREVIOUS),
            Key::Right if held.ctrl => self.command(NEXT),
            _ if held.ctrl || held.alt => {}
            Key::Left => self.skip(false),
            Key::Right => self.skip(true),
            Key::Up => self.choose(self.chosen.saturating_sub(1)),
            Key::Down => self.choose(self.chosen + 1),
            Key::PageUp => self.choose(self.chosen.saturating_sub(page)),
            Key::PageDown => self.choose(self.chosen + page),
            Key::Home => self.choose(0),
            Key::End => self.choose(usize::MAX),
            Key::Enter if self.seen.list.is_empty() => self.command(OPEN),
            Key::Enter => self.command(PLAY_THIS),
            Key::Function(10) => self.window.popup_menu(self.size.0 / 2, self.size.1 / 2, self.menu()),
            Key::Character(plain) => match key.character.unwrap_or(plain).to_ascii_lowercase() {
                ' ' => self.command(PLAY),
                // Plus is the key with the equals sign on many keyboards.
                '+' | '=' => self.louder(1),
                '-' | '_' => self.louder(-1),
                'r' => self.command(REPEAT),
                _ => {}
            },
            _ => {}
        }
    }

    /// One of the keys for music, whatever window has the keyboard.
    fn media(&mut self, media: Media) {
        match media {
            Media::PlayPause => self.command(PLAY),
            Media::Next => self.command(NEXT),
            Media::Previous => self.command(PREVIOUS),
            Media::Stop => self.tell(Order::Stop),
        }
    }

    fn mouse_down(&mut self, (x, y): (i32, i32), button: MouseButton, clicks: u8) {
        let target = self.target_at(x, y);
        (self.hover, self.stale) = (target, true);
        if let Target::Row(row) = target {
            self.choose(row);
        }
        if button == MouseButton::Right {
            if matches!(target, Target::Row(_) | Target::List) {
                self.window.popup_menu(x, y, self.menu());
            }
            return;
        }
        if button != MouseButton::Left {
            return;
        }
        self.pressed = Some(target);
        match target {
            // Where he puts it is heard when he lets go.
            Target::Place => {
                self.taken_at = self.place.value();
                self.place.press(x);
            }
            Target::Volume => {
                if let Some(volume) = self.level.press(x) {
                    self.set_volume(volume);
                }
            }
            Target::Scrollbar => self.top = self.scrollbar.press(x, y).unwrap_or(self.top),
            Target::Row(_) if clicks == 2 => self.command(PLAY_THIS),
            _ => {}
        }
    }

    fn mouse_move(&mut self, x: i32, y: i32) {
        match self.pressed {
            Some(Target::Place) => self.stale |= self.place.drag(x).is_some(),
            Some(Target::Volume) => {
                if let Some(volume) = self.level.drag(x) {
                    self.set_volume(volume);
                }
            }
            Some(Target::Scrollbar) => {
                if let Some(top) = self.scrollbar.drag(x, y) {
                    (self.top, self.stale) = (top, true);
                }
            }
            _ => {
                let hover = self.target_at(x, y);
                self.stale |= hover != self.hover;
                self.hover = hover;
            }
        }
    }

    fn mouse_up(&mut self, x: i32, y: i32) {
        let Some(pressed) = self.pressed.take() else { return };
        self.stale = true;
        self.scrollbar.release();
        self.level.release();
        // Whoever has only touched the knob does not want to hear the last moment again.
        if self.place.release() && self.place.value() != self.taken_at {
            self.seek(self.place.value());
        }
        self.hover = self.target_at(x, y);
        if let Target::Button(command) = pressed
            && self.hover == pressed
        {
            self.command(command);
        }
    }

    fn wheel(&mut self, x: i32, y: i32, delta: i32) {
        match self.target_at(x, y) {
            Target::Volume => self.louder(-i64::from(delta)),
            Target::Place => (0..delta.unsigned_abs()).for_each(|_| self.skip(delta < 0)),
            Target::Row(_) | Target::List | Target::Scrollbar => self.scroll(i64::from(delta) * WHEEL_ROWS),
            _ => {}
        }
    }

    /// The files and folders that are carried over the window.
    fn carried() -> Option<Vec<String>> {
        match drag::carried()? {
            Carried::Files(paths) if !paths.is_empty() => Some(paths),
            _ => None,
        }
    }

    fn resized(&mut self) {
        let (width, height) = self.window.size();
        self.size = (width as i32, height as i32);
        // The colours may be others as well.
        self.stale = true;
    }

    fn handle(&mut self, event: WindowEvent) {
        match event {
            // There is nothing here that could be lost.
            WindowEvent::Close | WindowEvent::CloseRequest => self.ended = true,
            WindowEvent::Resized => {
                self.resized();
                self.choose(self.chosen);
            }
            WindowEvent::Focus(has_focus) => {
                (self.has_focus, self.stale) = (has_focus, true);
                if has_focus {
                    self.tell(Order::Look);
                }
            }
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::Media(media) => self.media(media),
            WindowEvent::MouseDown { x, y, button, clicks, .. } => self.mouse_down((x, y), button, clicks),
            WindowEvent::MouseMove { x, y } => self.mouse_move(x, y),
            WindowEvent::MouseUp { x, y, button: MouseButton::Left } => self.mouse_up(x, y),
            WindowEvent::MouseLeave => {
                self.stale |= self.hover != Target::Nothing;
                self.hover = Target::Nothing;
            }
            WindowEvent::Wheel { x, y, delta } => self.wheel(x, y, delta),
            WindowEvent::DragOver { .. } => {
                self.stale |= self.takes.is_none();
                let takes = *self.takes.get_or_insert_with(|| Self::carried().is_some());
                self.window.answer_drop(if takes { Effect::Use } else { Effect::Nothing });
            }
            WindowEvent::DragLeave => (self.takes, self.stale) = (None, true),
            WindowEvent::Drop { .. } => {
                (self.takes, self.stale) = (None, true);
                if let Some(paths) = Self::carried() {
                    test_line!("player", "let go here: {}", paths.join(", "));
                    self.tell(Order::Take(paths));
                }
            }
            WindowEvent::Again => {
                if let Some(file) = self.window.asked().filter(|file| !file.is_empty()) {
                    self.tell(Order::Open(path::normalize(path::ROOT, &file)));
                }
            }
            WindowEvent::Menu(Some(command)) => self.command(command),
            _ => {}
        }
    }

    // --- What shows ------------------------------------------------------------------

    /// Draws again what has changed.
    fn refresh(&mut self) {
        let strip = self.strip_now();
        if self.stale {
            self.stale = false;
            self.arrange();
            self.window.draw(|canvas| {
                self.paint(canvas);
                canvas.bounds()
            });
        } else if strip != self.strip {
            self.arrange();
            let layout = self.layout();
            self.window.draw_part(layout.strip, |painter| self.paint_strip(painter, &layout));
        }
        self.strip = strip;
        if env::is_test() {
            self.tell_tests();
        }
    }

    /// Says what the window shows, for the tests: in English, whatever the language is.
    fn tell_tests(&mut self) {
        let shown = &self.seen.shown;
        let file = shown.path.as_deref().unwrap_or("nothing");
        let song = match (shown.now, &shown.info) {
            (Now::Playing, Some(info)) => {
                let length = length(info).map_or_else(|| "?".into(), clock);
                format!("playing {file}, {}, {} Hz, {} channels, {length}", info.format, info.rate, info.channels)
            }
            (Now::Paused, _) => format!("paused {file} at {}", clock(self.place_ms())),
            _ => format!("stopped, {file}"),
        };
        let wrong = match (&shown.wrong, &self.seen.nothing_in) {
            (Some(Wrong::File { path, why: Why::Disk(error) }), _) => {
                format!("cannot play {path}: {}", widgets::explain_in_english(*error))
            }
            (Some(Wrong::File { path, why: Why::Media(error) }), _) => format!("cannot play {path}: {error}"),
            (Some(Wrong::Sound(error)), _) => format!("cannot play anything: {error}"),
            (None, Some(folder)) => format!("nothing to play in {folder}"),
            (None, None) => String::new(),
        };
        let place = self.seen.list.current().map_or(0, |at| at + 1);
        let list = format!("file {place} of {}", self.seen.list.len());
        let heard = if self.seen.is_heard { "" } else { ", not heard" };
        let how = format!("volume {} %, repeat {}{heard}", self.volume, self.repeat.word());
        let now = Told { song, list, wrong, how };
        for (line, before) in [
            (&now.wrong, &self.told.wrong),
            (&now.song, &self.told.song),
            (&now.list, &self.told.list),
            (&now.how, &self.told.how),
        ] {
            if line != before && !line.is_empty() {
                test_line!("player", "{line}");
            }
        }
        self.told = now;
    }

    /// Keeps for the next time what the user has chosen.
    fn keep(&self, (volume, repeat): (u8, Repeat)) {
        // There is nobody left to be told if the disk does not take it.
        if self.volume != volume {
            let _ = registry::write(VOLUME_KEY, &Value::Number(self.volume.into()));
        }
        if self.repeat != repeat {
            let _ = registry::write(REPEAT_KEY, &Value::Text(self.repeat.word().into()));
        }
    }
}

/// How loud it was the last time, and what was repeated.
fn kept() -> (u8, Repeat) {
    let volume = registry::read_number(VOLUME_KEY).and_then(|volume| u8::try_from(volume).ok());
    let repeat = registry::read_text(REPEAT_KEY).and_then(|word| Repeat::from_word(&word));
    (volume.filter(|volume| *volume <= 100).unwrap_or(100), repeat.unwrap_or_default())
}

/// The program: plays the files that it is started with, until its window is closed.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("{}", tr("Player shows itself in a window, and the system has given it none."));
        return 1;
    };
    let (volume, repeat) = kept();
    let sound = match Sound::start(window.poster(), volume, repeat) {
        Ok(sound) => sound,
        Err(error) => {
            let text = tf!("Nothing can be played: {why}.", why = shown(&error).to_string());
            widgets::Dialog::message(tr("Player"), &text).warning().run(&window, &mut |canvas| {
                let bounds = canvas.bounds();
                duffos_sdk::gui::painter::Painter::new(canvas).fill(bounds, duffos_sdk::gui::theme::SURFACE);
            });
            return 1;
        }
    };
    let mut front = Front::new(window, sound, volume, repeat);
    let mut files: Vec<String> =
        env::arguments().filter(|word| !word.is_empty()).map(|file| path::normalize(&env::folder(), file)).collect();
    match files.len() {
        0 => {}
        1 => files.drain(..).for_each(|file| front.tell(Order::Open(file))),
        _ => front.tell(Order::Take(files)),
    }
    while !front.ended {
        front.look();
        front.refresh();
        let mut event = match front.rest() {
            Some(milliseconds) => front.window.next_event_timeout(milliseconds),
            None => Some(front.window.next_event()),
        };
        // And all that have piled up behind it.
        while let Some(next) = event
            && !front.ended
        {
            front.handle(next);
            event = front.window.poll_event();
        }
    }
    front.keep((volume, repeat));
    0
}
