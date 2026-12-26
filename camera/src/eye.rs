//! The camera behind the window: which one it is, what it is told, and what comes from it.
//!
//! Two threads do that. One has the camera: it looks which ones are plugged in, takes the one
//! that is wanted and puts the pieces of its pictures together. The system keeps those for a fifth
//! of a second at most, for a fast camera for less, so this thread does nothing else. The second
//! one makes pixels of the bytes, which takes a while for a photograph. When it is behind, it takes
//! the newest picture and leaves out those before.
//!
//! The window says what the user wants ([`Eye::want`]) and never waits. What there is to say lies
//! ready for it ([`Eye::seen`]), and so does the newest picture ([`Eye::picture`]).
//!
//! The camera is on for as long as the window is there, and off when this lets go of it: when
//! another one is wanted, or another size, and at the end of the program whatever ends it.

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use alloc::{format, vec};
use core::mem;

use duffos_picture::Picture;
use duffos_sdk::gui::window::Poster;
use duffos_sdk::lang::tr;
use duffos_sdk::sync::{Condvar, Mutex};
use duffos_sdk::thread;
use duffos_sdk::usb::{self, Device, Holder, Interface, Setup};
use duffos_sdk::{Error, test_line, time};
use duffos_uvc::{Agreed, Assembler, Camera, Form, Size, Way, Wire, agree, draw, read};

/// The class of cameras, and the subclass of the interface that the pictures come over.
const CLASS_VIDEO: u8 = 0x0E;
const PICTURES: u8 = 2;

/// The tables for a photograph lie on the stack.
const STACK_BYTES: u64 = 256 * 1024;
/// How often it is looked whether a camera is there or free, and how often while one is on whether
/// the user has plugged in another.
const LOOK_MS: u64 = 500;
const LOOK_AROUND_MS: u64 = 2000;
/// So long a camera may take to answer.
const ANSWER_MS: u64 = 2000;
/// How long one waits for something to come before the user is asked again what he wants.
const WAIT_MS: u64 = 200;
/// So long a camera may send no picture before the window says so. Some take a second to begin, and
/// some send one in two seconds when it is dark.
const PATIENCE_MS: u64 = 5000;
/// So many bytes there is room for at a time.
const PIECE: usize = 64 * 1024;
/// A packet of a bulk endpoint is a multiple of this long, unless it is the last one.
const LEAST_PACKET: usize = 64;
/// Of the pictures between two looks at the clock so many have to be damaged, and one of so many, for the
/// window to say so.
const MANY: u64 = 3;
const ONE_OF: u64 = 8;

/// A camera that is plugged in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    device: Device,
    /// What it calls itself, with a number behind it if another one has the same name.
    pub name: String,
}

impl Known {
    /// What it is recognised by when it is plugged in again: who made it and which one it is. With
    /// the port behind it, because somebody may have two of the same.
    pub fn key(&self) -> String {
        let Device { vendor, product, interface, place, .. } = &self.device;
        format!("{vendor:04x}:{product:04x}:{interface} {place}")
    }

    /// The program that has it, if that is another one.
    fn holder(&self) -> Option<&str> {
        match &self.device.holder {
            Holder::Nobody => None,
            Holder::System(name) | Holder::Program(name) => Some(name),
        }
    }

    fn is(&self, other: &Self) -> bool {
        (self.device.device, self.device.interface) == (other.device.device, other.device.interface)
    }
}

/// How it is with the camera.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Now {
    /// Nobody has looked yet.
    #[default]
    Unknown,
    /// None is plugged in. Whether one was until just now, and which.
    Nothing(Option<String>),
    /// A program has it, with this name.
    InUse(String),
    /// It is on. Its first picture may still be to come.
    On,
    /// It is on, and no picture has come for a while; whether what has come was damaged.
    NoPicture { damaged: bool },
    /// It sends nothing but pictures in these forms, which cannot be read here.
    Unreadable(Vec<String>),
    /// It has not agreed to anything.
    Refuses,
    /// It cannot be had.
    Wrong(Error),
}

/// What there is to say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    pub cameras: Vec<Known>,
    pub now: Now,
    /// The one that is on, or that would be, and the sizes that it has.
    pub camera: Option<Known>,
    pub sizes: Vec<Size>,
    pub size: Size,
    /// How many pictures it sends in a second.
    pub a_second: u32,
    /// Many of its pictures arrive damaged.
    pub is_torn: bool,
    /// For how many times a camera was switched on. Pictures of another time are old ones.
    pub times: u64,
}

/// What the user wants.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wishes {
    /// The [key](Known::key) of a camera; without one it is the first that is free.
    pub camera: Option<String>,
    pub size: Option<Size>,
    /// How often he has said "try again".
    pub tries: u32,
    pub is_over: bool,
}

/// A picture as it came, still to be made pixels of.
struct Raw {
    form: Form,
    size: Size,
    bytes: Vec<u8>,
    times: u64,
}

/// What lies between the two threads and the window.
#[derive(Default)]
struct Drawn {
    /// The newest picture, and for the how-manyth time the camera was on when it was taken.
    newest: Option<(Picture, u64)>,
    /// The pixels of one that nobody needs any more.
    spare: Vec<u32>,
    /// When the last one was drawn, and how many could not be.
    last: u64,
    bad: u64,
}

struct Shared {
    window: Poster,
    seen: Mutex<Seen>,
    wishes: Mutex<Wishes>,
    /// Something else is wanted.
    wished: Condvar,
    raw: Mutex<Option<Raw>>,
    /// There is something to draw.
    came: Condvar,
    drawn: Mutex<Drawn>,
}

/// The way to the camera.
pub struct Eye(Arc<Shared>);

/// Why a camera is not on any more.
enum End {
    /// Something else is wanted.
    Wish,
    Gone,
    /// Another program was faster.
    InUse,
    /// It stays like this until the user wants something else, or pulls it out.
    Stuck(Now),
}

impl Eye {
    /// Starts the threads. They tell `window` when there is something else to be seen.
    pub fn start(window: Poster, wishes: Wishes) -> Result<Self, Error> {
        let shared = Arc::new(Shared {
            window,
            seen: Mutex::default(),
            wishes: Mutex::new(wishes),
            wished: Condvar::new(),
            raw: Mutex::new(None),
            came: Condvar::new(),
            drawn: Mutex::default(),
        });
        let of_drawer = shared.clone();
        thread::Builder::new("camera: drawing").stack_bytes(STACK_BYTES).spawn(move || of_drawer.draw())?;
        let of_reader = shared.clone();
        thread::Builder::new("camera: pictures").spawn(move || of_reader.look())?;
        Ok(Self(shared))
    }

    pub fn seen(&self) -> Seen {
        self.0.seen.lock().clone()
    }

    pub fn want(&self, change: impl FnOnce(&mut Wishes)) {
        change(&mut self.0.wishes.lock());
        self.0.wished.notify_all();
    }

    /// Puts the newest picture into the place of `old`, if there is one that was not fetched
    /// yet. Returns for the how-manyth time the camera was on when it was taken.
    pub fn picture(&self, old: &mut Option<Picture>) -> Option<u64> {
        let mut drawn = self.0.drawn.lock();
        let (picture, times) = drawn.newest.take()?;
        if let Some(old) = old.replace(picture) {
            drawn.spare = old.pixels;
        }
        Some(times)
    }
}

/// The cameras that are plugged in, in the order in which that was done.
fn plugged() -> Vec<Known> {
    let is_camera = |device: &Device| (device.class.class, device.class.subclass) == (CLASS_VIDEO, PICTURES);
    let mut cameras: Vec<Known> = Vec::new();
    for device in usb::list().unwrap_or_default().into_iter().filter(is_camera) {
        let own = if device.name.is_empty() { tr("USB camera") } else { &device.name };
        let namesakes = cameras.iter().filter(|known| known.device.name == device.name).count();
        let name = if namesakes == 0 { own.to_string() } else { format!("{own} ({})", namesakes + 1) };
        cameras.push(Known { name, device });
    }
    cameras
}

/// The one that the user has chosen, if it is there: at the same port, or else at any.
fn chosen<'a>(cameras: &'a [Known], key: Option<&str>) -> Option<&'a Known> {
    let key = key?;
    let kind = |key: &str| key.split(' ').next().map(String::from);
    let same = cameras.iter().find(|camera| camera.key() == key);
    same.or_else(|| cameras.iter().find(|camera| kind(&camera.key()) == kind(key)))
}

/// What a camera is asked and told, over its interface.
struct Line<'a> {
    interface: &'a Interface,
    /// Why it was over, if it is not the camera that has refused.
    end: Option<Error>,
}

impl Line<'_> {
    fn answer(&mut self, result: Result<usize, Error>) -> Option<usize> {
        if let Err(error @ (Error::DeviceGone | Error::Interrupted | Error::NotAllowed)) = result {
            self.end = Some(error);
        }
        result.ok()
    }
}

impl Wire for Line<'_> {
    fn ask(&mut self, question: Setup, answer: &mut [u8]) -> Option<usize> {
        let result = self.interface.ask(question, answer, ANSWER_MS);
        self.answer(result)
    }

    fn tell(&mut self, request: Setup, data: &[u8]) -> bool {
        let result = self.interface.control(request, data, ANSWER_MS);
        self.answer(result).is_some()
    }
}

impl From<Error> for End {
    fn from(error: Error) -> Self {
        match error {
            Error::DeviceGone | Error::NoSuchDevice => Self::Gone,
            Error::InUse => Self::InUse,
            _ => Self::Stuck(Now::Wrong(error)),
        }
    }
}

impl Shared {
    /// Leaves something for the window, and tells it if it is something new.
    fn say(&self, change: impl FnOnce(&mut Seen)) {
        let mut seen = self.seen.lock();
        let before = seen.clone();
        change(&mut seen);
        let is_new = *seen != before;
        drop(seen);
        if is_new {
            // If the window has not even looked at what was said before, it finds this too.
            let _ = self.window.post(0);
        }
    }

    /// Waits so long, or until something else is wanted than this.
    fn wait(&self, wishes: &Wishes, milliseconds: u64) {
        drop(self.wished.wait_while_for(self.wishes.lock(), milliseconds, |now| now == wishes));
    }

    // --- The thread that has the camera ----------------------------------------------

    fn look(&self) {
        // The one that was there, and is not any more.
        let mut gone = None;
        // One that cannot be used, and what the user wanted when that was found.
        let mut stuck: Option<(Known, Wishes, Now)> = None;
        loop {
            let mut wishes = self.wishes.lock().clone();
            if wishes.is_over {
                return;
            }
            let cameras = plugged();
            let free = || cameras.iter().find(|camera| camera.holder().is_none());
            let Some(camera) = chosen(&cameras, wishes.camera.as_deref()).or_else(free).or(cameras.first()).cloned() else {
                self.say(|seen| *seen = Seen { now: Now::Nothing(gone.clone()), times: seen.times, ..Seen::default() });
                self.wait(&wishes, LOOK_MS);
                continue;
            };
            gone = None;
            stuck = stuck.filter(|(known, wanted, _)| known.is(&camera) && *wanted == wishes);
            let now = match (&stuck, camera.holder()) {
                (Some((.., now)), _) => now.clone(),
                (None, Some(holder)) => Now::InUse(holder.into()),
                (None, None) => {
                    self.say(|seen| (seen.cameras, seen.camera) = (cameras.clone(), Some(camera.clone())));
                    match self.watch(&camera, &mut wishes) {
                        End::Wish => {}
                        End::Gone => gone = Some(camera.name),
                        // The next look shows who has it.
                        End::InUse => self.wait(&wishes, LOOK_MS),
                        End::Stuck(now) => stuck = Some((camera, wishes, now)),
                    }
                    continue;
                }
            };
            self.say(|seen| {
                *seen = Seen { cameras, camera: Some(camera), now, times: seen.times, ..Seen::default() };
            });
            self.wait(&wishes, LOOK_MS);
        }
    }

    /// Has a camera until something else is wanted. `wishes` are those that were followed last.
    fn watch(&self, camera: &Known, wishes: &mut Wishes) -> End {
        let mut interface = match Interface::open(&camera.device) {
            Ok(interface) => interface,
            Err(error) => return error.into(),
        };
        let Some(described) = read(interface.descriptors(), camera.device.interface, camera.device.speed) else {
            return End::Stuck(Now::Refuses);
        };
        loop {
            let end = self.switch_on(camera, &described, wishes, &mut interface);
            // For another size it need not be given back, and nobody hears that it was switched off for a
            // moment. A camera with a bulk endpoint has no other way to be told that it is to stop.
            let now = self.wishes.lock().clone();
            let is_other_size = now != *wishes && now == Wishes { size: now.size, ..wishes.clone() };
            if !matches!(end, End::Wish) || !is_other_size || described.bulk.is_some() {
                return end;
            }
            if let Err(error) = interface.choose(0) {
                return error.into();
            }
            *wishes = now;
        }
    }

    /// Agrees with a camera on a picture, switches it on, and leaves it on until something else is wanted.
    fn switch_on(&self, camera: &Known, described: &Camera, wishes: &Wishes, interface: &mut Interface) -> End {
        let sizes = described.sizes();
        let Some(size) = wishes.size.filter(|size| sizes.contains(size)).or(described.usual_size()) else {
            return End::Stuck(Now::Unreadable(described.others.clone()));
        };
        let mut why = Now::Refuses;
        for mode in described.to_try(size) {
            let mut line = Line { interface, end: None };
            let agreed = match (agree(described, mode, &mut line), line.end) {
                (_, Some(error)) => return error.into(),
                (Err(_), None) => continue,
                (Ok(agreed), None) => agreed,
            };
            if let Way::Packets(setting) = &agreed.way {
                match interface.choose(setting.number) {
                    Ok(()) => {}
                    Err(error @ (Error::DeviceGone | Error::Interrupted | Error::NotAllowed)) => return error.into(),
                    // The bus may have no room for so much. A smaller picture needs less.
                    Err(error) => {
                        why = Now::Wrong(error);
                        continue;
                    }
                }
            }
            self.say(|seen| {
                (seen.now, seen.sizes, seen.size) = (Now::On, sizes.clone(), agreed.mode.size);
                (seen.a_second, seen.is_torn) = (duffos_uvc::per_second(agreed.interval), false);
                seen.times += 1;
            });
            let times = self.seen.lock().times;
            let (width, height) = agreed.mode.size;
            test_line!("camera", "{} is on: {}, {width} x {height}", camera.name, agreed.mode.form.name());
            let mut assembler = Assembler::new(&agreed);
            let end = self.film(camera, wishes, interface, &agreed, &mut assembler, times);
            let (good, bad) = assembler.counts();
            // Nothing of it is to be drawn any more. What is seen stays until the window has heard why.
            *self.raw.lock() = None;
            test_line!("camera", "{} is off after {good} pictures, and {bad} that were damaged", camera.name);
            return end;
        }
        End::Stuck(why)
    }

    /// Takes the pictures of a camera, one after the other.
    fn film(&self, camera: &Known, wishes: &Wishes, interface: &Interface, agreed: &Agreed, assembler: &mut Assembler, times: u64) -> End {
        let mut buffer = vec![0; PIECE];
        // How much of a piece of a bulk endpoint has come.
        let mut come = 0;
        let begun = time::uptime_ms();
        {
            let mut drawn = self.drawn.lock();
            (drawn.last, drawn.bad) = (begun, 0);
        }
        let (mut looked, mut before) = (begun, (0, 0));
        // When something of a picture came the last time.
        let mut heard = None;
        loop {
            let result = match &agreed.way {
                Way::Packets(setting) => interface.stream(setting.endpoint, &mut buffer, WAIT_MS).map(|packets| {
                    for packet in packets {
                        // Between two pictures some send packets with nothing in them.
                        if packet.is_some_and(|packet| packet.first().is_some_and(|&header| packet.len() > header.into())) {
                            heard = Some(time::uptime_ms());
                        }
                        match packet {
                            Some(packet) if assembler.packet(packet) => self.hand_over(agreed, assembler.picture(), times),
                            Some(_) => {}
                            None => assembler.lost(),
                        }
                    }
                }),
                &Way::Bulk { endpoint, piece_bytes } => {
                    let room = PIECE.min(piece_bytes - come);
                    let asked = time::uptime_ms();
                    interface.read(endpoint, &mut buffer[..room], WAIT_MS).map(|count| {
                        heard = Some(time::uptime_ms());
                        come += count;
                        // It is also over when the time is. Then the piece goes on.
                        let is_short = count < room && (!count.is_multiple_of(LEAST_PACKET) || time::uptime_ms() < asked + WAIT_MS);
                        let is_last = is_short || come == piece_bytes;
                        if is_last {
                            come = 0;
                        }
                        if assembler.piece(&buffer[..count], is_last) {
                            self.hand_over(agreed, assembler.picture(), times);
                        }
                    })
                }
            };
            match result {
                Ok(()) | Err(Error::TimedOut) => {}
                Err(error) => return error.into(),
            }
            if *self.wishes.lock() != *wishes {
                return End::Wish;
            }

            let now = time::uptime_ms();
            let (last, unreadable) = {
                let drawn = self.drawn.lock();
                (drawn.last, drawn.bad)
            };
            let is_late = now >= last + PATIENCE_MS;
            let damaged = heard.is_some_and(|heard| heard + PATIENCE_MS / 2 > now);
            if is_late || self.seen.lock().now != Now::On {
                self.say(|seen| seen.now = if is_late { Now::NoPicture { damaged } } else { Now::On });
            }
            if now >= looked + LOOK_AROUND_MS {
                looked = now;
                let counts = (assembler.counts().0, assembler.counts().1 + unreadable);
                let (good, bad) = (counts.0 - before.0, counts.1 - before.1);
                before = counts;
                let cameras = plugged();
                let other = chosen(&cameras, wishes.camera.as_deref()).filter(|chosen| !chosen.is(camera));
                if other.is_some() {
                    return End::Wish;
                }
                // Who has it, that is this program, is nothing to say.
                self.say(|seen| {
                    seen.is_torn = bad >= MANY && bad * ONE_OF >= good + bad;
                    if seen.cameras.len() != cameras.len() || seen.cameras.iter().zip(&cameras).any(|(old, new)| !old.is(new)) {
                        seen.cameras = cameras;
                    }
                });
            }
        }
    }

    /// Gives a picture to the thread that draws. If one still lies there, nobody will draw that.
    fn hand_over(&self, agreed: &Agreed, bytes: &[u8], times: u64) {
        let mut raw = self.raw.lock();
        let mut own = raw.take().map(|old| old.bytes).unwrap_or_default();
        own.clear();
        if own.try_reserve(bytes.len()).is_ok() {
            own.extend_from_slice(bytes);
            *raw = Some(Raw { form: agreed.mode.form, size: agreed.mode.size, bytes: own, times });
            self.came.notify_one();
        }
    }

    // --- The thread that draws -------------------------------------------------------

    fn draw(&self) {
        loop {
            let Some(Raw { form, size, bytes, times }) = self.came.wait_while(self.raw.lock(), |raw| raw.is_none()).take() else {
                continue;
            };
            let spare = mem::take(&mut self.drawn.lock().spare);
            let result = draw(form, size, &bytes, spare);
            let mut drawn = self.drawn.lock();
            match result {
                Ok(picture) => {
                    let is_waited_for = drawn.newest.is_none();
                    if let Some((old, _)) = drawn.newest.replace((picture, times)) {
                        drawn.spare = old.pixels;
                    }
                    drawn.last = time::uptime_ms();
                    drop(drawn);
                    if is_waited_for {
                        let _ = self.window.post(0);
                    }
                }
                Err(_) => drawn.bad += 1,
            }
        }
    }
}
