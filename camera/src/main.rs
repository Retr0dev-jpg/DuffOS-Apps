//! Camera: shows what a camera sees while it sees it, and takes pictures.
//!
//! ```text
//! Space, Enter    take a picture             C      the next camera
//! M               like in a mirror, or not   F10    the menu: the camera, the size
//! +, -            a larger picture, a smaller one
//! ```
//!
//! What the window shows is as large as there is room for, and not stretched. The picture in the file is as
//! the camera has sent it, in its own size and never like in a mirror: then what is written on
//! a sheet that somebody holds up can be read.
//!
//! The window never waits for the camera. Two threads look after that (`eye.rs`), and another one
//! puts a picture into its file (`photo.rs`). How a camera is spoken to is in the crate
//! `duffos-uvc`, with its tests. `paint.rs` draws.
//!
//! As long as this program has the camera, the taskbar says so, as it does for any other program.

#![no_std]
#![no_main]

extern crate alloc;

mod eye;
mod paint;
mod photo;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_picture::Picture;
use duffos_sdk::files::{FsError, path};
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::menu::MenuItem;
use duffos_sdk::gui::resize::{self, Part, Source};
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::gui::{theme, view, widgets};
use duffos_sdk::lang::{shown, tf, tr};
use duffos_sdk::registry::{self, Value};
use duffos_sdk::thread::JoinHandle;
use duffos_sdk::{env, println, test_line, time};
use duffos_uvc::Size;

use eye::{Eye, Known, Now, Seen, Wishes};

duffos_sdk::program! {
    main: main,
    id: "camera",
    name: "Camera",
    version: env!("CARGO_PKG_VERSION"),
    window: "720x596",
    window_min: "400x300",
    icon: "#C4572E block 4 4 56 56 12; #FFFFFF ring 32 27 14 5, disc 32 27 5, line 32 43 32 50 5, line 21 51 43 51 5",
    single: "yes",
    // It reads what any camera sends that somebody plugs in, so it is held to what it needs.
    asks: "camera, pictures",
    about: "Shows what a camera sees and takes pictures.",
}

/// What is kept from one time to the next: which camera, how large, and whether it is shown like in a mirror.
const CAMERA_KEY: &str = "apps/camera/camera";
const SIZE_KEY: &str = "apps/camera/size";
const MIRROR_KEY: &str = "apps/camera/mirror";

/// So long nothing is said about a camera that is being switched on: many are faster.
const SOON_MS: u64 = 300;
/// So long the window says where a picture has gone.
const SAID_MS: u64 = 10_000;
/// A key that is held down comes again and again, the second time after half a second, or later if the
/// computer has much to do. Whoever holds Space wants one picture, so what comes sooner than this after the
/// last one is the same press.
const HELD_MS: u64 = 1000;

// --- What can be done ----------------------------------------------------------------

/// The buttons, and the items of the menu.
const TAKE: u16 = 1;
const MENU: u16 = 2;
const AGAIN: u16 = 3;
const MIRROR: u16 = 4;
/// From here on the cameras, and the sizes.
const CAMERAS: u16 = 0x100;
const SIZES: u16 = 0x200;

/// Something that the bar says for a while: what has become of a picture, and in the second line
/// which one that is, or why.
struct Message {
    title: &'static str,
    words: String,
    is_bad: bool,
    until: u64,
}

struct Front {
    window: Rc<Window>,
    size: (i32, i32),
    eye: Eye,
    seen: Seen,
    /// The size that was asked for, until the camera is on with it, or with the nearest that it can do.
    wanted: Option<Size>,
    /// The newest picture, and for the how-manyth time the camera was on when it was taken.
    picture: Option<Picture>,
    times: u64,
    /// Its pixels as the window shows them, and where they are.
    drawn: Vec<u32>,
    drawn_at: Rect,
    /// Since when a camera is being switched on, as long as nothing has come from it.
    waits_since: Option<u64>,
    is_mirror: bool,
    keeping: Option<JoinHandle<Result<String, FsError>>>,
    message: Option<Message>,
    /// When the key that takes a picture came the last time.
    key_came: Option<u64>,
    /// The button that the pointer is over, and the one that is held down.
    hover: Option<u16>,
    pressed: Option<u16>,
    stale: bool,
    /// The window is closed.
    ended: bool,
    /// What the tests were told last.
    told: String,
}

/// Where a picture of this size goes in a room of that size: as large as it fits, in the
/// middle.
fn fitted((width, height): Size, room: Rect) -> Rect {
    let [width, height, across, down] = [width.into(), height.into(), i64::from(room.w), i64::from(room.h)];
    // The side there is less room for says how large it is.
    let (w, h) = if width * down >= height * across { (across, height * across / width) } else { (width * down / height, down) };
    let (w, h) = (w.max(1) as i32, h.max(1) as i32);
    Rect::new(room.x + (room.w - w) / 2, room.y + (room.h - h) / 2, w, h)
}

impl Front {
    fn new(window: Rc<Window>, eye: Eye, is_mirror: bool) -> Self {
        let (width, height) = window.size();
        Self {
            window,
            size: (width as i32, height as i32),
            seen: eye.seen(),
            eye,
            wanted: None,
            picture: None,
            times: 0,
            drawn: Vec::new(),
            drawn_at: Rect::new(0, 0, 0, 0),
            waits_since: Some(time::uptime_ms()),
            is_mirror,
            keeping: None,
            message: None,
            key_came: None,
            hover: None,
            pressed: None,
            stale: true,
            ended: false,
            told: String::new(),
        }
    }

    // --- The camera --------------------------------------------------------------------

    /// Whether there is a picture of the camera that is on now.
    fn is_live(&self) -> bool {
        self.seen.now == Now::On && self.picture.is_some() && self.times == self.seen.times
    }

    /// Takes over what the threads have left. Returns whether there is a new picture.
    fn look(&mut self) -> bool {
        let seen = self.eye.seen();
        let was_live = self.is_live();
        self.stale |= seen != self.seen;
        if seen.times != self.seen.times {
            self.wanted = None;
        }
        self.seen = seen;
        let times = self.eye.picture(&mut self.picture);
        self.times = times.unwrap_or(self.times);
        let is_live = self.is_live();
        self.stale |= is_live != was_live;

        let waits = matches!(self.seen.now, Now::Unknown | Now::On) && !is_live;
        let was_soon = self.is_soon();
        self.waits_since = waits.then(|| self.waits_since.unwrap_or_else(time::uptime_ms));
        self.stale |= self.is_soon() != was_soon;
        if self.message.as_ref().is_some_and(|message| message.until <= time::uptime_ms()) {
            (self.message, self.stale) = (None, true);
        }
        if self.keeping.as_ref().is_some_and(JoinHandle::is_finished) {
            self.kept();
        }
        times.is_some() && is_live
    }

    /// Whether the user has waited long enough for a camera to be told that it is being switched on.
    fn is_soon(&self) -> bool {
        self.waits_since.is_some_and(|since| time::uptime_ms() < since + SOON_MS)
    }

    /// How long the window can wait for an event.
    fn rest(&self) -> Option<u64> {
        let now = time::uptime_ms();
        let soon = self.waits_since.map(|since| since + SOON_MS).filter(|&until| until > now);
        let said = self.message.as_ref().map(|message| message.until);
        // Its last words may come a moment before the thread is over.
        let kept = self.keeping.as_ref().map(|_| now + 100);
        [soon, said, kept].into_iter().flatten().min().map(|until| until.saturating_sub(now).max(1))
    }

    fn choose_camera(&mut self, place: usize) {
        if let Some(camera) = self.seen.cameras.get(place) {
            let key = camera.key();
            // There is nobody who has to be told if the registry does not take it.
            let _ = registry::write(CAMERA_KEY, &Value::Text(key.clone()));
            self.eye.want(|wishes| wishes.camera = Some(key));
        }
    }

    /// Whether this is the camera that is on, or would be.
    fn is_on(&self, camera: &Known) -> bool {
        self.seen.camera.as_ref().is_some_and(|on| on.is(camera))
    }

    fn next_camera(&mut self) {
        if self.seen.cameras.len() > 1 {
            let now = self.seen.cameras.iter().position(|camera| self.is_on(camera)).unwrap_or(0);
            self.choose_camera((now + 1) % self.seen.cameras.len());
        }
    }

    fn choose_size(&mut self, size: Size) {
        let _ = registry::write(SIZE_KEY, &Value::Text(format!("{}x{}", size.0, size.1)));
        self.wanted = Some(size);
        self.eye.want(|wishes| wishes.size = Some(size));
    }

    /// The next size that is larger, or smaller. The largest one is the first.
    fn step_size(&mut self, is_larger: bool) {
        let sizes = &self.seen.sizes;
        let now = self.wanted.unwrap_or(self.seen.size);
        let Some(place) = sizes.iter().position(|&size| size == now) else { return };
        let next = if is_larger { place.checked_sub(1) } else { Some(place + 1) };
        if let Some(&size) = next.and_then(|next| sizes.get(next)) {
            self.choose_size(size);
        }
    }

    // --- Taking a picture ----------------------------------------------------------------

    fn say(&mut self, title: &'static str, words: String, is_bad: bool) {
        self.message = Some(Message { title, words, is_bad, until: time::uptime_ms() + SAID_MS });
        self.stale = true;
    }

    /// Takes the picture that is seen.
    fn take(&mut self) {
        let Some(picture) = self.picture.clone() else { return };
        self.stale = true;
        self.message = None;
        match photo::keep(picture, self.window.poster()) {
            Ok(keeping) => self.keeping = Some(keeping),
            Err(error) => self.say(tr("The picture was not saved"), shown(&error).to_string(), true),
        }
    }

    /// Says what has become of the picture.
    fn kept(&mut self) {
        let Some(keeping) = self.keeping.take() else { return };
        match keeping.join() {
            Ok(file) => {
                test_line!("camera", "kept {file}");
                let name = path::file_name(&file).unwrap_or(&file);
                self.say(tr("Saved in Pictures"), name.into(), false);
            }
            Err(error) => {
                test_line!("camera", "a picture could not be kept: {}", widgets::explain_in_english(error));
                self.say(tr("The picture was not saved"), widgets::explain(error).into(), true);
            }
        }
    }

    // --- What the user does ----------------------------------------------------------

    fn can(&self, command: u16) -> bool {
        match command {
            TAKE => self.is_live() && self.keeping.is_none(),
            _ => true,
        }
    }

    fn command(&mut self, command: u16) {
        if !self.can(command) {
            return;
        }
        match command {
            TAKE => self.take(),
            MENU => {
                let button = self.layout().menu;
                self.window.popup_menu(button.x, button.y, self.menu());
            }
            AGAIN => self.eye.want(|wishes| wishes.tries += 1),
            MIRROR => {
                self.is_mirror = !self.is_mirror;
                let _ = registry::write(MIRROR_KEY, &Value::YesNo(self.is_mirror));
                test_line!("camera", "like in a mirror: {}", if self.is_mirror { "yes" } else { "no" });
                self.lay_picture();
                self.stale = true;
            }
            CAMERAS..SIZES => self.choose_camera(usize::from(command - CAMERAS)),
            SIZES.. => {
                if let Some(&size) = self.seen.sizes.get(usize::from(command - SIZES)) {
                    self.choose_size(size);
                }
            }
            _ => {}
        }
    }

    fn menu(&self) -> Vec<MenuItem> {
        let ticked = |command: u16, label: &str, is_so: bool| {
            let item = MenuItem::new(command, label);
            if is_so { item.icon(Icon::Check) } else { item }
        };
        let mut items = Vec::from([MenuItem::new(TAKE, tr("Take a picture")).shortcut("Space").enabled(self.can(TAKE))]);
        items.push(MenuItem::separator());
        for (camera, command) in self.seen.cameras.iter().zip(CAMERAS..SIZES) {
            items.push(ticked(command, &camera.name, self.is_on(camera)));
        }
        if !self.seen.cameras.is_empty() {
            items.push(MenuItem::separator());
        }
        if !self.seen.sizes.is_empty() {
            let size = |(&size, command)| ticked(command, &paint::size_words(size), size == self.seen.size);
            items.push(MenuItem::new(0, tr("Size of the picture")).submenu(self.seen.sizes.iter().zip(SIZES..).map(size).collect()));
        }
        items.push(ticked(MIRROR, tr("Like in a mirror"), self.is_mirror).shortcut("M"));
        items
    }

    fn key(&mut self, key: KeyEvent) {
        let held = key.modifiers;
        match key.key {
            Key::Function(10) => self.command(MENU),
            _ if held.ctrl || held.alt => {}
            Key::Enter if self.asks_again() => self.command(AGAIN),
            Key::Enter | Key::Character(' ') => {
                let now = time::uptime_ms();
                let is_held = self.key_came.replace(now).is_some_and(|came| now < came + HELD_MS);
                if !is_held {
                    self.command(TAKE);
                }
            }
            Key::Character(plain) => match key.character.unwrap_or(plain).to_ascii_lowercase() {
                'm' => self.command(MIRROR),
                'c' => self.next_camera(),
                // Plus is the key with the equals sign on many keyboards.
                '+' | '=' => self.step_size(true),
                '-' | '_' => self.step_size(false),
                _ => {}
            },
            _ => {}
        }
    }

    fn handle(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Close | WindowEvent::CloseRequest => self.ended = true,
            WindowEvent::Resized => {
                let (width, height) = self.window.size();
                self.size = (width as i32, height as i32);
                self.lay_picture();
                // The colours may be others as well, and the language.
                self.stale = true;
            }
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::MouseDown { x, y, button, .. } => {
                (self.hover, self.stale) = (self.button_at(x, y), true);
                match button {
                    MouseButton::Left => self.pressed = self.hover,
                    MouseButton::Right => self.window.popup_menu(x, y, self.menu()),
                    MouseButton::Middle => {}
                }
            }
            WindowEvent::MouseMove { x, y } => {
                let hover = self.button_at(x, y);
                self.stale |= hover != self.hover;
                self.hover = hover;
            }
            WindowEvent::MouseUp { x, y, button: MouseButton::Left } => {
                self.hover = self.button_at(x, y);
                if let Some(pressed) = self.pressed.take() {
                    self.stale = true;
                    if self.hover == Some(pressed) {
                        self.command(pressed);
                    }
                }
            }
            WindowEvent::MouseLeave => {
                self.stale |= self.hover.is_some();
                self.hover = None;
            }
            WindowEvent::Menu(Some(command)) => self.command(command),
            _ => {}
        }
    }

    // --- What shows ------------------------------------------------------------------

    /// Makes the pixels of the picture for the room that there is for it.
    fn lay_picture(&mut self) {
        let Some(picture) = &self.picture else { return };
        let size = (picture.width, picture.height);
        let rect = fitted(size, self.layout().room);
        let (width, height) = (rect.w as u32, rect.h as u32);
        self.drawn.resize(width as usize * height as usize, 0);
        let part = Part { pixels: &mut self.drawn, width, left: 0, top: 0 };
        let source = Source::new(&picture.pixels, picture.width);
        if (width, height) == size {
            resize::nearest(source, width, height, part);
        } else if width < size.0 {
            resize::shrunk(source, width, height, part);
        } else {
            resize::bilinear(source, width, height, part);
        }
        if self.is_mirror {
            self.drawn.chunks_exact_mut(width as usize).for_each(<[u32]>::reverse);
        }
        view::lay(&mut self.drawn, width as usize, (0, 0), [theme::CHROME; 2]);
        self.drawn_at = rect;
    }

    /// Draws again what has changed.
    fn refresh(&mut self, is_new: bool) {
        if is_new {
            self.lay_picture();
        }
        if self.stale {
            self.stale = false;
            self.window.draw(|canvas| {
                self.paint(canvas);
                canvas.bounds()
            });
        } else if is_new {
            self.window.draw_part(self.drawn_at, |painter| self.paint_picture(painter));
        }
        if env::is_test() {
            self.tell_tests();
        }
    }

    /// Says how it is with the camera, for the tests: in English, whatever the language is.
    fn tell_tests(&mut self) {
        let name = self.seen.camera.as_ref().map_or("nothing", |camera| camera.name.as_str());
        let line = match &self.seen.now {
            Now::Unknown => return,
            Now::On if !self.is_live() => return,
            Now::On => format!("shows {name}, {} x {}", self.seen.size.0, self.seen.size.1),
            Now::Nothing(None) => "no camera is connected".into(),
            Now::Nothing(Some(gone)) => format!("{gone} was pulled out"),
            Now::InUse(program) => format!("{name} is in use by {program}"),
            Now::NoPicture { damaged: true } => format!("the pictures of {name} arrive damaged"),
            Now::NoPicture { damaged: false } => format!("{name} sends no picture"),
            Now::Unreadable(forms) => format!("{name} sends what cannot be read: {}", forms.join(", ")),
            Now::Refuses => format!("{name} refuses"),
            Now::Wrong(error) => format!("{name} cannot be switched on: {error}"),
        };
        let torn = if self.seen.is_torn && self.is_live() { ", many of them damaged" } else { "" };
        let line = line + torn;
        if line != self.told {
            test_line!("camera", "{line}");
            self.told = line;
        }
    }
}

/// What the user chose the last time.
fn kept() -> (Wishes, bool) {
    let size = registry::read_text(SIZE_KEY).and_then(|text| {
        let (width, height) = text.split_once('x')?;
        Some((width.parse().ok()?, height.parse().ok()?))
    });
    let camera = registry::read_text(CAMERA_KEY).filter(|key| !key.is_empty());
    (Wishes { camera, size, ..Wishes::default() }, registry::read_yes_no(MIRROR_KEY).unwrap_or(true))
}

/// The program: shows the camera until its window is closed.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("{}", tr("Camera shows itself in a window, and the system has given it none."));
        return 1;
    };
    let (wishes, is_mirror) = kept();
    let eye = match Eye::start(window.poster(), wishes) {
        Ok(eye) => eye,
        Err(error) => {
            println!("{}", tf!("The camera cannot be looked after: {why}.", why = shown(&error)));
            return 1;
        }
    };
    let mut front = Front::new(window, eye, is_mirror);
    while !front.ended {
        let is_new = front.look();
        front.refresh(is_new);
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
    front.eye.want(|wishes| wishes.is_over = true);
    // A picture that was taken a moment ago is not to be lost.
    front.kept();
    0
}
