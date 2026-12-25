//! What the window and the thread that draws the pages have between them.
//!
//! The window lays its [`Wishes`] on the desk, all of them each time, and never waits.
//! The thread takes one after the other, the most urgent one first, and lays what comes of
//! it beside them ([`Told`]); one value among the events of the window says that something
//! is there. If what the thread is busy with is not among the wishes any more, or something
//! more urgent is, it is asked to stop.
//!
//! A document belongs to the thread that has opened it, and each document has a desk of its
//! own. One that is damaged, or that grows without end when it is unpacked, can end its
//! thread at any moment ([`Builder::spawn_alone`]). That is why the thread asks for no memory
//! while it has the desk to itself: it would leave it locked.

use alloc::collections::BTreeSet;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::hint::black_box;
use core::mem;
use core::ops::Range;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_sdk::files::{self as fs, FsError};
use duffos_sdk::gui::color::{self, Color, PixelLayout};
use duffos_sdk::gui::window::{Poster, Window};
use duffos_sdk::sync::{Condvar, Mutex};
use duffos_sdk::thread::Builder;
use duffos_sdk::{Error, mem as memory, system, time};
use pdf::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use pdf::{Cache, Heading, Link, PageError, Places, Sheet, Spot, Strip, Text, draw};

/// Everything in a document that can be within something else needs 128 KiB, measured in
/// step 9.30.
pub const STACK_BYTES: u64 = 512 * 1024;
/// So much may lie on the desk until the window has looked at it.
const PLACES: usize = 16;
/// So many bytes of a file are read at a time.
const PIECE: usize = 256 * 1024;
/// Whoever draws a page or reads its text gives up after so long: some have no end.
const LONGEST_MS: u64 = 60_000;
/// And after so long everything else comes first that is wanted meanwhile.
const LONG_MS: u64 = 10_000;
/// Where there is too little memory for a page it is drawn smaller, down to this part of
/// what was wanted.
const COARSEST: f64 = 0.2;
/// Of a word that is everywhere so many places are shown.
const MOST_HITS: usize = 10_000;

/// The password of a document. It is wiped when nobody needs it any more.
pub struct Password(Vec<u8>);

impl Password {
    pub fn new(words: &str) -> Self {
        Self(words.as_bytes().to_vec())
    }

    fn words(&self) -> &str {
        str::from_utf8(&self.0).unwrap_or_default()
    }
}

impl Drop for Password {
    fn drop(&mut self) {
        self.0.fill(0);
        // Nobody reads it any more, and without this the compiler would know that.
        black_box(&self.0);
    }
}

/// The bytes of a file, which several threads read.
#[derive(Clone)]
pub struct File(Arc<Vec<u8>>);

impl AsRef<[u8]> for File {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

/// What a thread needs to open a document.
#[derive(Clone)]
pub struct Source {
    pub path: String,
    /// The file, if it was read before.
    pub file: Option<File>,
    pub password: Option<Arc<Password>>,
}

/// Why a document cannot be shown.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// It wants a password, or another one.
    Locked,
    Disk(FsError),
    /// It is larger than what a program may have here.
    TooLarge { needs: u64 },
    NoMemory,
    Damaged,
    /// Locked in a way that is not known here.
    UnknownLock,
}

impl From<FsError> for Why {
    fn from(error: FsError) -> Self {
        Self::Disk(error)
    }
}

/// Why a page of it cannot.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    NoMemory,
    /// Nobody waits that long.
    TooSlow,
    /// It has ended the thread that drew it.
    Fatal,
}

/// What the window wants of a page: its number, and how many pixels a point is to have.
pub type Wanted = (usize, f64);

/// A word that is looked for.
#[derive(Clone)]
pub struct Search {
    /// Which search it is.
    pub number: u32,
    pub needle: Arc<[char]>,
    /// The page it begins with. It goes on to the end, and then from the beginning.
    pub from: usize,
    /// How many pages were looked through.
    pub done: usize,
    /// Pages whose text has ended a thread already.
    pub silent: Arc<BTreeSet<usize>>,
}

impl Search {
    /// The page that is looked through next, in a document with so many.
    pub fn page(&self, count: usize) -> usize {
        (self.from + self.done) % count.max(1)
    }
}

/// All that the window wants, from the most to the least urgent.
#[derive(Default)]
pub struct Wishes {
    /// The pages that are in view.
    pub pages: Vec<Wanted>,
    /// The pages of which the text and the links are needed.
    pub texts: Vec<usize>,
    pub outline: bool,
    pub search: Option<Search>,
    /// The pages that will be in view next.
    pub ahead: Vec<Wanted>,
}

/// What the thread is doing.
#[derive(Clone)]
pub enum Job {
    Open,
    Page(Wanted),
    Text(usize),
    Outline,
    Search(Search),
}

/// The places of a word on a page: which characters, and where they are.
pub type Hit = (Range<usize>, Vec<Spot>);

/// What comes of it.
pub enum Told {
    /// The file was read.
    Read(File),
    Opened(Strip),
    Wrong(Why),
    Page { wanted: Wanted, sheet: Result<Sheet, Fault> },
    Text(usize, Text, Vec<Link>),
    Outline(Vec<Heading>),
    /// The word is on this page.
    Found { number: u32, page: usize, hits: Vec<Hit> },
    /// It was looked for on all pages.
    Searched(u32),
}

struct State {
    wishes: Wishes,
    doing: Option<Job>,
    /// Pages that have taken long, the last ones of them. What is beside such a page does not
    /// wait for it.
    slow: Vec<usize>,
    told: Vec<Told>,
    /// The window knows that something is there.
    has_rung: bool,
    /// The document is not wanted any more.
    is_over: bool,
}

pub struct Desk {
    state: Mutex<State>,
    /// Something has changed for the thread.
    bell: Condvar,
    /// What the thread is doing is not wanted any more.
    stop: AtomicBool,
    window: Poster,
    /// The value that says that something was told. The next one says that the thread is
    /// gone.
    number: u64,
}

/// What the window needs while others take all the memory they get: its picture, once more
/// while it changes its size, a menu or a panel over it, and letters.
pub fn kept_for_the_window() -> usize {
    let screen = system::info().screen.map_or(0, |screen| screen.width as usize * screen.height as usize);
    let most = memory::info().limit as usize / 4;
    (3 * 4 * screen + 4 * 1024 * 1024).min(most)
}

impl Desk {
    /// Opens a document in a thread of its own. `number` is the first of two values that
    /// the window will hear.
    pub fn open(source: Source, window: &Window, number: u64) -> Result<Arc<Self>, Error> {
        let state = State {
            wishes: Wishes::default(),
            doing: Some(Job::Open),
            slow: Vec::with_capacity(PLACES),
            told: Vec::with_capacity(PLACES),
            has_rung: false,
            is_over: false,
        };
        let desk = Arc::new(Self {
            state: Mutex::new(state),
            bell: Condvar::new(),
            stop: AtomicBool::new(false),
            window: window.poster(),
            number,
        });
        let (theirs, poster) = (desk.clone(), desk.window);
        // There is room again as soon as the window looks at what it has heard by now.
        let last_words = move || while poster.post(number + 1) == Err(Error::Busy) && time::sleep_ms(10).is_ok() {};
        let builder = Builder::new("pages").stack_bytes(STACK_BYTES);
        builder.spawn_alone(kept_for_the_window(), move || work(&theirs, &source), last_words)?;
        Ok(desk)
    }

    // --- What the window does ---------------------------------------------------------

    /// Lays all wishes on the desk, in the place of those that lie there.
    pub fn wish(&self, mut wishes: Wishes) {
        let mut state = self.state.lock();
        // What is done already, and not looked at yet, is not done once more.
        for told in &state.told {
            match told {
                Told::Page { wanted, .. } => {
                    wishes.pages.retain(|page| page != wanted);
                    wishes.ahead.retain(|page| page != wanted);
                }
                Told::Text(page, ..) => wishes.texts.retain(|text| text != page),
                Told::Outline(_) => wishes.outline = false,
                Told::Searched(number) if wishes.search.as_ref().is_some_and(|search| search.number == *number) => {
                    wishes.search = None;
                }
                _ => {}
            }
        }
        // The search goes on from where it is.
        if let (Some(new), Some(old)) = (&mut wishes.search, &state.wishes.search)
            && new.number == old.number
        {
            new.done = new.done.max(old.done);
        }
        // This one is let go of behind the lock.
        let before = mem::replace(&mut state.wishes, wishes);
        if let Some(doing) = &state.doing
            && !state.wishes.goes_on(doing, &state.slow)
        {
            self.stop.store(true, Ordering::Relaxed);
        }
        drop(state);
        drop(before);
        self.bell.notify_all();
    }

    /// What has come of the wishes since the last time.
    pub fn news(&self) -> Vec<Told> {
        let empty = Vec::with_capacity(PLACES);
        let mut state = self.state.lock();
        state.has_rung = false;
        let told = mem::replace(&mut state.told, empty);
        drop(state);
        self.bell.notify_all();
        told
    }

    /// How many pages were looked through for the word that is looked for.
    pub fn searched(&self) -> usize {
        self.state.lock().wishes.search.as_ref().map_or(0, |search| search.done)
    }

    /// What the thread was doing last.
    pub fn doing(&self) -> Option<Job> {
        self.state.lock().doing.clone()
    }

    /// The document is not wanted any more. The thread hears of it when it looks; one
    /// large picture can take it seconds, and nobody waits for that.
    pub fn close(&self) {
        let mut state = self.state.lock();
        state.is_over = true;
        let wishes = mem::take(&mut state.wishes);
        self.stop.store(true, Ordering::Relaxed);
        drop(state);
        drop(wishes);
        self.bell.notify_all();
    }

    // --- What the thread does ---------------------------------------------------------

    fn stops(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// The most urgent of what is to be done; waits until there is something. `None` once
    /// nobody wants anything any more.
    fn next(&self) -> Option<Job> {
        let mut state = self.state.lock();
        state.doing = None;
        loop {
            if state.is_over {
                return None;
            }
            if let Some(job) = state.wishes.first(&state.slow) {
                self.stop.store(false, Ordering::Relaxed);
                state.doing = Some(job.clone());
                return Some(job);
            }
            state = self.bell.wait(state);
        }
    }

    /// Whether a page that is being drawn has to wait now that it has taken so long: then
    /// something else is wanted that has not.
    fn has_to_wait(&self, page: usize, taken: u64) -> bool {
        let state = self.state.lock();
        (taken > LONG_MS || state.slow.contains(&page)) && state.wishes.has_more_than(page, &state.slow)
    }

    /// Puts a page that has taken long behind all the others, from now on.
    fn put_behind(&self, page: usize) {
        let mut state = self.state.lock();
        if !state.slow.contains(&page) {
            if state.slow.len() == PLACES {
                state.slow.remove(0);
            }
            state.slow.push(page);
        }
    }

    /// Lays something on the desk, and takes the wish for it away.
    fn tell(&self, told: Told) {
        let mut state = self.state.lock();
        while state.told.len() == PLACES && !state.is_over {
            state = self.bell.wait(state);
        }
        if state.is_over {
            // Nobody will ever look at it, and it is let go of behind the lock.
            drop(state);
            return;
        }
        state.wishes.is_done(&told);
        state.told.push(told);
        let has_rung = mem::replace(&mut state.has_rung, true);
        drop(state);
        if !has_rung {
            // There is one of these values at most for each document, so there is room as
            // soon as the window looks at what it hears.
            while self.window.post(self.number) == Err(Error::Busy) && time::sleep_ms(10).is_ok() {}
        }
    }

    /// One more page was looked through.
    fn searched_one(&self, number: u32) {
        let mut state = self.state.lock();
        if let Some(search) = state.wishes.search.as_mut().filter(|search| search.number == number) {
            search.done += 1;
        }
    }
}

impl Wishes {
    /// What is to be done first. What has to do with a page that is slow comes behind all
    /// else that is in view. Asks for no memory.
    fn first(&self, slow: &[usize]) -> Option<Job> {
        if let Some(page) = self.pages.iter().find(|page| !slow.contains(&page.0)) {
            Some(Job::Page(*page))
        } else if let Some(page) = self.texts.iter().find(|page| !slow.contains(page)) {
            Some(Job::Text(*page))
        } else if self.outline {
            Some(Job::Outline)
        } else if let Some(search) = &self.search {
            Some(Job::Search(search.clone()))
        } else if let Some(page) = self.pages.first() {
            Some(Job::Page(*page))
        } else if let Some(page) = self.texts.first() {
            Some(Job::Text(*page))
        } else {
            self.ahead.first().map(|page| Job::Page(*page))
        }
    }

    /// Whether something is wanted that has nothing to do with this page, or with one that
    /// is slow.
    fn has_more_than(&self, page: usize, slow: &[usize]) -> bool {
        let is_other = |other: usize| other != page && !slow.contains(&other);
        self.pages.iter().any(|other| is_other(other.0))
            || self.texts.iter().any(|other| is_other(*other))
            || self.outline
            || self.search.is_some()
    }

    /// Whether something that is being done is still wanted, and nothing is more urgent.
    fn goes_on(&self, doing: &Job, slow: &[usize]) -> bool {
        let is_urgent = |page: &Wanted| !slow.contains(&page.0);
        let has_urgent = self.pages.iter().any(is_urgent);
        match doing {
            Job::Open => true,
            Job::Page(page) if self.pages.contains(page) => is_urgent(page) || !self.has_more_than(page.0, slow),
            Job::Page(page) => self.pages.is_empty() && self.ahead.contains(page),
            // This takes a moment, and is needed for a page that is there.
            Job::Text(page) => self.texts.contains(page) && !(has_urgent && slow.contains(page)),
            Job::Outline => !has_urgent && self.outline,
            Job::Search(old) => !has_urgent && self.search.as_ref().is_some_and(|search| search.number == old.number),
        }
    }

    fn is_done(&mut self, told: &Told) {
        match told {
            Told::Page { wanted, .. } => {
                self.pages.retain(|page| page != wanted);
                self.ahead.retain(|page| page != wanted);
            }
            Told::Text(page, ..) => self.texts.retain(|text| text != page),
            Told::Outline(_) => self.outline = false,
            Told::Searched(number) if self.search.as_ref().is_some_and(|search| search.number == *number) => {
                // The word is not let go of here: the thread has it as well.
                self.search = None;
            }
            _ => {}
        }
    }
}

/// Reads a file, if it is not larger than what may be used.
fn read(path: &str, stop: &dyn Fn() -> bool) -> Result<File, Why> {
    let found = fs::metadata(path)?;
    if found.is_dir {
        return Err(FsError::IsAFolder.into());
    }
    // As much again is needed for looking into it, and for the pages.
    if found.size > memory::info().limit / 2 {
        return Err(Why::TooLarge { needs: 2 * found.size });
    }
    let size = usize::try_from(found.size).map_err(|_| Why::NoMemory)?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(size).map_err(|_| Why::NoMemory)?;
    bytes.resize(size, 0);
    let mut done = 0;
    while done < size && !stop() {
        let end = size.min(done + PIECE);
        match fs::read_at(path, done as u64, &mut bytes[done..end])? {
            // The file has become shorter meanwhile.
            0 => break,
            count => done += count,
        }
    }
    bytes.truncate(done);
    Ok(File(Arc::new(bytes)))
}

/// Opens the document in a file.
pub fn open(file: &File, password: Option<&Password>) -> Result<Pdf, Why> {
    let words = password.map_or("", Password::words);
    match Pdf::new_with_password(Rc::new(file.clone()), words) {
        // Programs that repair a document would find pages where there are none.
        Ok(pdf) if pdf.pages().is_empty() => Err(Why::Damaged),
        Ok(pdf) => Ok(pdf),
        Err(LoadPdfError::Decryption(DecryptionError::PasswordProtected)) => Err(Why::Locked),
        Err(LoadPdfError::Decryption(DecryptionError::UnsupportedAlgorithm)) => Err(Why::UnknownLock),
        Err(_) => Err(Why::Damaged),
    }
}

/// Draws a page; if there is not enough memory for it, in a smaller size than was wanted.
pub fn draw_what_fits<'a>(
    pdf: &'a Pdf,
    cache: &Cache<'a>,
    (page, wanted): Wanted,
    stop: &dyn Fn() -> bool,
) -> Result<Sheet, PageError> {
    let mut scale = wanted;
    loop {
        match draw(&pdf.pages()[page], scale, cache, stop) {
            Err(PageError::NoMemory) if scale > COARSEST * wanted => scale *= 0.7,
            Err(error) => return Err(error),
            Ok(mut sheet) => {
                for_the_screen(&mut sheet.pixels);
                return Ok(sheet);
            }
        }
    }
}

/// The text of a page: none where the page has no end, and `None` if something else is wanted
/// by now.
fn text_of<'a>(desk: &Desk, pdf: &'a Pdf, cache: &Cache<'a>, page: usize) -> Option<Text> {
    let begun = time::uptime_ms();
    let is_late = || time::uptime_ms() - begun > LONGEST_MS;
    match pdf::text(&pdf.pages()[page], cache, &|| desk.stops() || is_late()) {
        Err(_) if !is_late() => None,
        text => Some(text.unwrap_or_default()),
    }
}

/// Lays the parts of the pixels out as the screen has them.
fn for_the_screen(pixels: &mut [u32]) {
    if color::layout() != PixelLayout::BGR {
        for pixel in pixels {
            *pixel = Color::hex(*pixel & 0x00FF_FFFF).to_native();
        }
    }
}

/// What the thread does, from the beginning to the end.
fn work(desk: &Desk, source: &Source) {
    let read = match &source.file {
        Some(file) => Ok(file.clone()),
        None => read(&source.path, &|| desk.stops()).inspect(|file| desk.tell(Told::Read(file.clone()))),
    };
    let pdf = match read.and_then(|file| open(&file, source.password.as_deref())) {
        Ok(pdf) => pdf,
        Err(why) => return desk.tell(Told::Wrong(why)),
    };
    desk.tell(Told::Opened(Strip::new(&pdf)));

    let cache = Cache::new();
    let count = pdf.pages().len();
    let mut places = None;
    let mut found = 0;
    while let Some(job) = desk.next() {
        match job {
            Job::Open => {}
            Job::Page(wanted) => {
                let begun = time::uptime_ms();
                let taken = || time::uptime_ms() - begun;
                let is_late = || {
                    let taken = taken();
                    taken > LONGEST_MS || desk.has_to_wait(wanted.0, taken)
                };
                let sheet = match draw_what_fits(&pdf, &cache, wanted, &|| desk.stops() || is_late()) {
                    Ok(sheet) => Ok(sheet),
                    // Somebody has scrolled on.
                    Err(PageError::Stopped) if desk.stops() => continue,
                    Err(PageError::Stopped) => {
                        desk.put_behind(wanted.0);
                        if taken() <= LONGEST_MS {
                            continue;
                        }
                        Err(Fault::TooSlow)
                    }
                    Err(PageError::NoMemory | PageError::TooLarge) => Err(Fault::NoMemory),
                };
                desk.tell(Told::Page { wanted, sheet });
            }
            Job::Text(page) => {
                let Some(text) = text_of(desk, &pdf, &cache, page) else { continue };
                let places = places.get_or_insert_with(|| Places::new(&pdf));
                desk.tell(Told::Text(page, text, places.links(page)));
            }
            Job::Outline => {
                let places = places.get_or_insert_with(|| Places::new(&pdf));
                desk.tell(Told::Outline(places.outline()));
            }
            Job::Search(search) => {
                let number = search.number;
                if search.done == 0 {
                    found = 0;
                }
                if search.done == count || found >= MOST_HITS {
                    desk.tell(Told::Searched(number));
                    continue;
                }
                let page = search.page(count);
                if search.silent.contains(&page) {
                    desk.searched_one(number);
                    continue;
                }
                let Some(text) = text_of(desk, &pdf, &cache, page) else { continue };
                let hits: Vec<Hit> = text.find(&search.needle, MOST_HITS - found).into_iter().map(|range| (range.clone(), text.spots(range))).collect();
                if !hits.is_empty() {
                    found += hits.len();
                    desk.tell(Told::Found { number, page, hits });
                }
                desk.searched_one(number);
            }
        }
    }
}
