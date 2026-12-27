//! `stdio.h`: files that are read and written through memory of the program, so that a character at a time does not
//! become a call of the system each.
//!
//! What belongs to `printf` is in [`crate::print`].

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::alloc::Layout;
use core::ffi::{c_char, c_int, c_void};
use core::ptr::null_mut;

use duffos_sdk::Error;
use duffos_sdk::abi::handle;

use crate::error::{self, EINVAL, ENOTTY, ESPIPE};
use crate::only::{Place, only};
use crate::print::{Limited, Sink, text_at};
use crate::system;

/// What C has in the place of a character when there is none.
const EOF: c_int = -1;
/// How much of a file is in memory if nobody says: `BUFSIZ`.
const USUAL_ROOM: usize = 8192;
/// Room in front of what was read, for characters that the program puts back. C promises one.
const PUT_BACK: usize = 8;
/// What `printf` writes at once to a file that keeps nothing in memory, as that of the errors.
const GATHERED: usize = 512;
/// The folder for files that are only there for a while, and how their names begin: without a hyphen, for what stands behind one is
/// a version to Lua when it is given such a file as a module.
const TEMPORARY: &str = "/tmp/c_";
/// The bytes of a name there, with its end: `L_tmpnam`.
const NAME_BYTES: usize = 32;

/// When what the program writes goes to the system. The numbers are `_IOFBF`, `_IOLBF` and `_IONBF`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
enum Kept {
    /// When the memory for it is full.
    Full = 0,
    /// At the end of each line as well.
    Line = 1,
    /// At once.
    Nothing = 2,
}

/// An open file: C's `FILE`, of which a program only ever sees the address.
pub struct File {
    handle: u32,
    can_read: bool,
    can_write: bool,
    appends: bool,
    /// Not decided before the first byte is read or written.
    kept: Option<Kept>,
    room: usize,
    /// Memory for `room` bytes and those that are put back, as soon as it is needed.
    memory: Vec<u8>,
    /// What was read and not handed out yet is from here to there.
    from: usize,
    to: usize,
    /// What the program has written and the system has not got yet: so many bytes from the front. One of the two is
    /// always nothing.
    waits: usize,
    is_at_end: bool,
    has_failed: bool,
    /// The program at the other end, if this is one of `popen`.
    child: Option<system::Child>,
}

impl File {
    const fn new(handle: u32, can_read: bool, can_write: bool, appends: bool, kept: Option<Kept>) -> Self {
        Self {
            handle,
            can_read,
            can_write,
            appends,
            kept,
            room: USUAL_ROOM,
            memory: Vec::new(),
            from: 0,
            to: 0,
            waits: 0,
            is_at_end: false,
            has_failed: false,
            child: None,
        }
    }

    fn fails(&mut self, error: Error) {
        self.has_failed = true;
        error::told(error);
    }

    /// Decides what is kept in memory, if nobody has done so: lines where somebody may be looking on, and as much as
    /// there is room for otherwise.
    fn kept(&mut self) -> Kept {
        *self.kept.get_or_insert_with(|| match system::kind(self.handle) {
            Ok(handle::TERMINAL | handle::WRITTEN) => Kept::Line,
            _ => Kept::Full,
        })
    }

    /// Sees to it that there is memory. Without any the file has failed.
    fn has_memory(&mut self) -> bool {
        if self.kept() == Kept::Nothing {
            self.room = 1;
        }
        let bytes = PUT_BACK + self.room;
        if self.memory.len() < bytes {
            if self.memory.try_reserve_exact(bytes).is_err() {
                self.fails(Error::NoMemory);
                return false;
            }
            self.memory.resize(bytes, 0);
        }
        true
    }

    // --- Reading ------------------------------------------------------------------------

    /// Whether the program may read here. What it has written goes away first.
    fn begin_reading(&mut self) -> bool {
        if !self.can_read {
            self.fails(Error::BadHandle);
            return false;
        }
        self.flush()
    }

    /// Reads from the system straight to `to`. Zero is the end, or a mistake.
    fn fetch(&mut self, to: &mut [u8]) -> usize {
        // Whoever is asked something wants to see the question: C has what was written to lines go out first.
        if self.kept() != Kept::Full {
            show_output(self);
        }
        match system::read(self.handle, to) {
            Ok(count) => {
                self.is_at_end = count == 0;
                count
            }
            Err(error) => {
                self.fails(error);
                0
            }
        }
    }

    /// Fills the memory if there is nothing in it. `false` at the end, and at a mistake.
    fn fill(&mut self) -> bool {
        if self.from < self.to {
            return true;
        }
        // Once at the end, a file stays there until the program goes somewhere else in it.
        if self.is_at_end || !self.has_memory() {
            return false;
        }
        let mut memory = core::mem::take(&mut self.memory);
        let count = self.fetch(&mut memory[PUT_BACK..PUT_BACK + self.room]);
        self.memory = memory;
        (self.from, self.to) = (PUT_BACK, PUT_BACK + count);
        count > 0
    }

    /// Reads into all of `to`, or up to the end. Returns how many bytes that are.
    fn read(&mut self, to: &mut [u8]) -> usize {
        if !self.begin_reading() {
            return 0;
        }
        let mut done = 0;
        while done < to.len() {
            let rest = &mut to[done..];
            if self.from == self.to && !self.is_at_end && rest.len() >= self.room {
                // Not by way of the memory, if it is that much.
                match self.fetch(rest) {
                    0 => break,
                    count => done += count,
                }
            } else if self.fill() {
                let count = rest.len().min(self.to - self.from);
                rest[..count].copy_from_slice(&self.memory[self.from..self.from + count]);
                self.from += count;
                done += count;
            } else {
                break;
            }
        }
        done
    }

    fn next(&mut self) -> Option<u8> {
        if self.from == self.to && !(self.begin_reading() && self.fill()) {
            return None;
        }
        self.from += 1;
        Some(self.memory[self.from - 1])
    }

    /// Reads a line with its end, or what of it fits.
    fn line(&mut self, to: &mut [u8]) -> usize {
        if !self.begin_reading() {
            return 0;
        }
        let mut done = 0;
        while done < to.len() && self.fill() {
            let found = &self.memory[self.from..self.to.min(self.from + to.len() - done)];
            let end = found.iter().position(|byte| *byte == b'\n').map(|at| at + 1);
            let count = end.unwrap_or(found.len());
            to[done..done + count].copy_from_slice(&found[..count]);
            self.from += count;
            done += count;
            if end.is_some() {
                break;
            }
        }
        done
    }

    /// Puts a character back, to be read next.
    fn put_back(&mut self, byte: u8) -> bool {
        if !self.begin_reading() || !self.has_memory() {
            return false;
        }
        if self.from == self.to {
            (self.from, self.to) = (PUT_BACK, PUT_BACK);
        }
        if self.from == 0 {
            return false;
        }
        self.from -= 1;
        self.memory[self.from] = byte;
        self.is_at_end = false;
        true
    }

    // --- Writing ------------------------------------------------------------------------

    /// Whether the program may write here. What was read ahead is given up, so that it goes to where the
    /// program is, and not to where the system is.
    fn begin_writing(&mut self) -> bool {
        if !self.can_write {
            self.fails(Error::BadHandle);
            return false;
        }
        if self.from < self.to {
            let ahead = (self.to - self.from) as i64;
            (self.from, self.to) = (0, 0);
            let _ = system::seek(self.handle, -ahead, handle::FROM_HERE);
        }
        self.is_at_end = false;
        true
    }

    /// Hands bytes to the system. Returns how many it has taken: fewer after a mistake.
    fn hand_over(&mut self, data: &[u8]) -> usize {
        let mut done = 0;
        while done < data.len() {
            match system::write(self.handle, &data[done..]) {
                Ok(count) => done += count,
                Err(error) => {
                    self.fails(error);
                    break;
                }
            }
        }
        done
    }

    /// Hands over what waits. What the system does not take is gone: whoever tried again and again would never come
    /// to an end, and the program is told once.
    fn flush(&mut self) -> bool {
        let waits = core::mem::take(&mut self.waits);
        if waits == 0 {
            return true;
        }
        let memory = core::mem::take(&mut self.memory);
        let done = self.hand_over(&memory[..waits]);
        self.memory = memory;
        done == waits
    }

    /// Writes these bytes, and returns how many of them have gone somewhere.
    fn write(&mut self, data: &[u8]) -> usize {
        if !self.begin_writing() {
            return 0;
        }
        match self.kept() {
            Kept::Nothing => self.hand_over(data),
            Kept::Full => self.keep(data),
            Kept::Line => {
                // Up to the last line that ends in it, and then the rest.
                let end = data.iter().rposition(|byte| *byte == b'\n').map_or(0, |at| at + 1);
                let done = self.keep(&data[..end]);
                if end > 0 && (done < end || !self.flush()) {
                    return 0;
                }
                done + self.keep(&data[end..])
            }
        }
    }

    fn keep(&mut self, data: &[u8]) -> usize {
        if data.len() > self.room - self.waits.min(self.room) && !self.flush() {
            return 0;
        }
        if data.len() >= self.room {
            return self.hand_over(data);
        }
        if data.is_empty() || !self.has_memory() {
            return 0;
        }
        self.memory[self.waits..self.waits + data.len()].copy_from_slice(data);
        self.waits += data.len();
        data.len()
    }

    /// Has `f` write many small pieces, which go to the system together also if nothing is kept here.
    pub fn gather(&mut self, f: impl FnOnce(&mut dyn Sink) -> c_int) -> c_int {
        if self.kept() != Kept::Nothing {
            return f(self);
        }
        let mut gathered = Gathered { file: self, room: [0; GATHERED], used: 0 };
        let count = f(&mut gathered);
        if gathered.flush() { count } else { -1 }
    }

    // --- Places -------------------------------------------------------------------------

    /// Goes to another place. What `from` says is C's, and the same as the system's.
    fn seek(&mut self, distance: i64, from: u32) -> bool {
        if !self.flush() {
            return false;
        }
        // The system is ahead of the program by what was read and not handed out.
        let ahead = if from == handle::FROM_HERE { (self.to - self.from) as i64 } else { 0 };
        let moved = distance.checked_sub(ahead).ok_or(Error::BadArgument);
        match moved.and_then(|distance| system::seek(self.handle, distance, from)) {
            Ok(_) => {
                (self.from, self.to) = (0, 0);
                self.is_at_end = false;
                true
            }
            Err(error) => {
                self.no_place(error);
                false
            }
        }
    }

    /// Says why a place was refused: a pipe has none.
    fn no_place(&self, error: Error) {
        let is_no_file = error == Error::BadArgument && system::kind(self.handle).is_ok_and(|kind| kind != handle::FILE);
        error::set(if is_no_file { ESPIPE } else { error::number_of(error) });
    }

    /// Where the program is in the file.
    fn place(&mut self) -> i64 {
        // Whatever is added goes to the end, and nobody knows where that is before it is there.
        if self.appends && !self.flush() {
            return -1;
        }
        match system::seek(self.handle, 0, handle::FROM_HERE) {
            // Somebody can have put back more than there was.
            Ok(place) => (place as i64 - (self.to - self.from) as i64).max(0) + self.waits as i64,
            Err(error) => {
                self.no_place(error);
                -1
            }
        }
    }

    /// Lets go of the file. What it was is of no use any more.
    fn close(&mut self) -> bool {
        let is_written = self.flush();
        let closed = system::close(self.handle);
        if let Err(error) = closed {
            error::told(error);
        }
        is_written && closed.is_ok()
    }
}

impl Sink for File {
    fn put(&mut self, bytes: &[u8]) -> bool {
        self.write(bytes) == bytes.len()
    }
}

/// Small pieces that go to a file together.
struct Gathered<'a> {
    file: &'a mut File,
    room: [u8; GATHERED],
    used: usize,
}

impl Gathered<'_> {
    fn flush(&mut self) -> bool {
        let used = core::mem::take(&mut self.used);
        used == 0 || self.file.put(&self.room[..used])
    }
}

impl Sink for Gathered<'_> {
    fn put(&mut self, mut bytes: &[u8]) -> bool {
        while !bytes.is_empty() {
            if self.used == GATHERED && !self.flush() {
                return false;
            }
            let count = bytes.len().min(GATHERED - self.used);
            self.room[self.used..self.used + count].copy_from_slice(&bytes[..count]);
            self.used += count;
            bytes = &bytes[count..];
        }
        true
    }
}

// --- The files that are open ------------------------------------------------------------------

only! {
    /// What the program has from the start.
    static INPUT: File = File::new(handle::INPUT, true, false, false, None);
    static OUTPUT: File = File::new(handle::OUTPUT, false, true, false, None);
    static ERRORS: File = File::new(handle::ERRORS, false, true, false, Some(Kept::Nothing));
    /// The others, each in memory of its own ([`placed`]).
    static OPENED: Vec<*mut File> = Vec::new();
}

/// The three from the start, by their names.
#[cfg(not(test))]
mod names {
    use super::{ERRORS, File, INPUT, OUTPUT};

    #[repr(transparent)]
    struct Pointer(*mut File);

    // SAFETY: nobody changes the pointers. What they point at belongs to the one thread there is.
    unsafe impl Sync for Pointer {}

    #[unsafe(export_name = "stdin")]
    static STDIN: Pointer = Pointer(INPUT.address());
    #[unsafe(export_name = "stdout")]
    static STDOUT: Pointer = Pointer(OUTPUT.address());
    #[unsafe(export_name = "stderr")]
    static STDERR: Pointer = Pointer(ERRORS.address());
}

/// `stdout`.
pub fn output() -> *mut File {
    OUTPUT.place()
}

/// The three from the start.
fn from_the_start() -> [*mut File; 3] {
    [INPUT.place(), OUTPUT.place(), ERRORS.place()]
}

/// Hands over what was written to the output if that goes there line by line, before `reader` is read from.
fn show_output(reader: &File) {
    let output = OUTPUT.place();
    // `freopen` can put a file there that is read from as well. That one has nothing left to hand over: `begin_reading`.
    if core::ptr::eq(output, reader) {
        return;
    }
    // SAFETY: the pointer is that of a file that is always there. Whoever is reading has a reference to another one.
    let output = unsafe { &mut *output };
    if output.kept == Some(Kept::Line) {
        output.flush();
    }
}

/// Calls `f` for every file that is open, and says whether all of them were content. It asks for no memory: a program
/// that has none left comes here as well, when it ends, and loses nothing of what it has written.
fn each(f: impl Fn(&mut File) -> bool) -> bool {
    // SAFETY: here and below, the files are open and nobody uses one at this moment, and `f` does not change the list. The
    // reference to that is gone when the pointer has been copied.
    let ask = |file: *mut File| f(unsafe { &mut *file });
    let all = from_the_start().into_iter().map(&ask).fold(true, |all, one| all & one);
    let opened = (0..).map_while(|index| unsafe { &*OPENED.place() }.get(index).copied());
    opened.map(&ask).fold(all, |all, one| all & one)
}

/// Writes what waits anywhere, and closes everything: the end of the program.
pub fn close_all() {
    each(File::close);
}

/// What a text like `r+b` asks for.
fn mode_of(mode: &[u8]) -> Option<(u32, bool, bool, bool)> {
    let (first, rest) = mode.split_first()?;
    let both = rest.contains(&b'+');
    let making = if rest.contains(&b'x') { handle::NEW } else { handle::CREATE | handle::EMPTY };
    let (flags, can_read, can_write) = match first {
        b'r' => (0, true, both),
        b'w' => (making, both, true),
        b'a' => (handle::CREATE | handle::APPEND, both, true),
        _ => return None,
    };
    let flag = |is_wanted, flag| if is_wanted { flag } else { 0 };
    let flags = flags | flag(can_read, handle::READ) | flag(can_write, handle::WRITE);
    Some((flags, can_read, can_write, *first == b'a'))
}

/// Opens a file by two texts of the program.
///
/// # Safety
///
/// Both end with a zero byte.
unsafe fn open(path: *const c_char, mode: *const c_char) -> Option<File> {
    // SAFETY: the caller's promise.
    let (path, mode) = unsafe { (text_at(path), text_at(mode)) };
    let Some((flags, can_read, can_write, appends)) = mode_of(mode) else {
        error::set(EINVAL);
        return None;
    };
    let opened = core::str::from_utf8(path).map_err(|_| Error::BadText).and_then(|path| system::open(path, flags));
    let handle = opened.map_err(error::told).ok()?;
    if appends && !can_read {
        // Everything goes to the end anyway. But programs ask where they are, to know whether there is something in the file
        // already. What is no file has no places, and that is no mistake.
        let _ = system::seek(handle, 0, handle::FROM_END);
    }
    Some(File::new(handle, can_read, can_write, appends, None))
}

/// Has the Command Prompt run a command, whose output can be read from the file or whose input it is.
///
/// # Safety
///
/// Both end with a zero byte.
unsafe fn open_prompt(command: *const c_char, mode: *const c_char) -> Option<File> {
    // SAFETY: the caller's promise.
    let (command, mode) = unsafe { (text_at(command), text_at(mode)) };
    // A pipe goes one way.
    let (_, is_read, is_written, _) = mode_of(mode).filter(|(_, can_read, can_write, _)| can_read != can_write).or_else(|| {
        error::set(EINVAL);
        None
    })?;
    let begun = core::str::from_utf8(command).map_err(|_| Error::BadText).and_then(|line| system::begin_prompt(line, is_read));
    let (child, handle) = begun.map_err(error::told).ok()?;
    let mut file = File::new(handle, is_read, is_written, false, None);
    file.child = Some(child);
    Some(file)
}

/// Gives an open file an address, or closes it again if there is no memory for that.
fn placed(mut file: File) -> *mut File {
    // SAFETY: the reference is gone when the function is left, and nothing here looks at the list otherwise.
    let opened = unsafe { &mut *OPENED.place() };
    let has_room = opened.try_reserve(1).is_ok();
    // A `Box` asks for the same, and ends the program if there is nothing. That belongs to it from here on: `let_go`.
    // SAFETY: a file has a size.
    let place = if has_room { unsafe { system::memory(Layout::new::<File>()) }.cast::<File>() } else { null_mut() };
    if place.is_null() {
        file.close();
        error::told(Error::NoMemory);
        return null_mut();
    }
    // SAFETY: the memory is ours, and it was made for a file.
    unsafe { place.write(file) };
    opened.push(place);
    place
}

/// Has the place of a file that is closed go.
///
/// # Safety
///
/// Nobody uses it any more.
unsafe fn let_go(file: *mut File) {
    // SAFETY: nobody else has a reference to the list.
    let opened = unsafe { &mut *OPENED.place() };
    if let Some(index) = opened.iter().position(|other| *other == file) {
        opened.swap_remove(index);
        // SAFETY: `placed` has asked for the memory as a `Box` does, and the rest is the caller's promise.
        drop(unsafe { Box::from_raw(file) });
    } else {
        // One of the three from the start, whose place stays. Its number can be that of another file soon.
        // SAFETY: the place is there as long as the program runs.
        unsafe { file.write(File::new(handle::MAX_HANDLES, false, false, false, Some(Kept::Nothing))) };
    }
}

/// The name of a file that is not there, with an end behind it: nobody can guess it.
fn new_name(room: &mut [u8; NAME_BYTES]) -> Result<usize, Error> {
    let number = system::any_number()?;
    let mut text = Limited::new(room);
    let _ = core::fmt::write(&mut text, format_args!("{TEMPORARY}{number:016x}"));
    Ok(text.finish())
}

/// Opens a file that goes when it is closed, and when the program ends.
fn open_temporary() -> Result<File, Error> {
    let flags = handle::READ | handle::WRITE | handle::NEW | handle::REMOVE_WHEN_CLOSED;
    let mut room = [0; NAME_BYTES];
    loop {
        let length = new_name(&mut room)?;
        match system::open(core::str::from_utf8(&room[..length]).unwrap_or_default(), flags) {
            // A name that somebody has, after all.
            Err(Error::AlreadyExists) => {}
            opened => return opened.map(|handle| File::new(handle, true, true, false, None)),
        }
    }
}

/// 0, as C says that all went well, or what it has for the opposite.
fn answer(is_good: bool) -> c_int {
    if is_good { 0 } else { EOF }
}

/// Things of a size that are read or written, as bytes: `None` if there are none.
fn bytes_of(bytes: usize, count: usize) -> Option<usize> {
    // More than there is memory cannot be meant.
    bytes.checked_mul(count).filter(|all| *all != 0 && *all <= isize::MAX as usize)
}

/// How a text of a path is handed to the system.
///
/// # Safety
///
/// It ends with a zero byte.
unsafe fn path_at<'a>(path: *const c_char) -> Result<&'a str, Error> {
    // SAFETY: the caller's promise.
    core::str::from_utf8(unsafe { text_at(path) }).map_err(|_| Error::BadText)
}

// SAFETY, for what is called from C: a `FILE *` is one of the three from the start or came from `fopen`, `freopen` or
// `tmpfile` and was not closed, so there is a `File` at the address, and as there is one thread nobody else has a reference
// to it meanwhile. Memory that is read or written has the size that is given.
exported! {
    /// Opens a file: `r`, `w` or `a`, and `+`, `b` and `x` behind it.
    fn fopen(path: *const c_char, mode: *const c_char) -> *mut File {
        // SAFETY: the caller's promise.
        unsafe { open(path, mode) }.map_or(null_mut(), placed)
    }

    /// Closes what is there, and opens another file in its place, mostly in that of the output. Without a path it would be the
    /// same file for something else, which cannot be done here: then it is only closed.
    fn freopen(path: *const c_char, mode: *const c_char, file: *mut File) -> *mut File {
        // SAFETY: see above.
        let old = unsafe { &mut *file };
        let number = old.handle;
        old.close();
        let opened = if path.is_null() {
            error::set(EINVAL);
            None
        } else {
            // SAFETY: the caller's promise.
            unsafe { open(path, mode) }
        };
        let Some(mut new) = opened else {
            // SAFETY: C says that the file is closed now, so nobody uses it any more.
            unsafe { let_go(file) };
            return null_mut();
        };
        // The number from before: a program that is started from here gets what stands behind 0, 1 and 2.
        if system::put_in_place(new.handle, number).is_ok() {
            new.handle = number;
        }
        *old = new;
        file
    }

    fn fclose(file: *mut File) -> c_int {
        // SAFETY: see above.
        let is_good = unsafe { &mut *file }.close();
        // SAFETY: nobody uses the file any more, as C has it.
        unsafe { let_go(file) };
        answer(is_good)
    }

    /// Has the Command Prompt run a command while this program goes on. With `r` the file is what the command
    /// writes, and with `w` what it reads; everything else of it is as with `system`.
    fn popen(command: *const c_char, mode: *const c_char) -> *mut File {
        // SAFETY: the caller's promise.
        unsafe { open_prompt(command, mode) }.map_or(null_mut(), placed)
    }

    /// Closes a file of `popen`, waits until the command is over, and answers as `system` does.
    fn pclose(file: *mut File) -> c_int {
        // SAFETY: see above.
        let Some(child) = (unsafe { (*file).child.take() }) else {
            error::set(EINVAL);
            return -1;
        };
        // What could not be written any more is nothing against how the command has ended.
        // SAFETY: nobody uses the file any more, as C has it.
        unsafe {
            (*file).close();
            let_go(file);
        }
        system::ending(child).unwrap_or_else(|error| {
            error::told(error);
            -1
        })
    }

    /// Hands over what was written to a file, or to all of them.
    fn fflush(file: *mut File) -> c_int {
        if file.is_null() {
            return answer(each(File::flush));
        }
        // SAFETY: see above.
        answer(unsafe { (*file).flush() })
    }

    /// A file that is gone when it is closed.
    fn tmpfile() -> *mut File {
        open_temporary().map_err(error::told).map_or(null_mut(), placed)
    }

    /// The name for a file that nobody has. Without a place for it, it stands until the next call.
    fn tmpnam(name: *mut c_char) -> *mut c_char {
        only! {
            static NAME: [u8; NAME_BYTES] = [0; NAME_BYTES];
        }
        let place = if name.is_null() { NAME.place().cast() } else { name };
        // SAFETY: there is room for `L_tmpnam` bytes, as C wants it, here or at the caller.
        match new_name(unsafe { &mut *place.cast() }) {
            Ok(_) => place,
            Err(error) => {
                error::told(error);
                null_mut()
            }
        }
    }

    /// Removes a file or an empty folder.
    fn remove(path: *const c_char) -> c_int {
        // SAFETY: the caller's promise.
        answer(unsafe { path_at(path) }.and_then(system::remove).map_err(error::told).is_ok())
    }

    /// Gives a file or a folder another name. A file that has the name already goes.
    fn rename(from: *const c_char, to: *const c_char) -> c_int {
        // SAFETY: the caller's promise.
        let paths = unsafe { path_at(from).and_then(|from| Ok((from, path_at(to)?))) };
        answer(paths.and_then(|(from, to)| system::rename(from, to)).map_err(error::told).is_ok())
    }

    /// Whether somebody types what comes out of this handle, a line at a time.
    fn isatty(handle: c_int) -> c_int {
        match system::kind(handle as u32) {
            Ok(handle::TERMINAL) => 1,
            Ok(_) => {
                error::set(ENOTTY);
                0
            }
            Err(error) => {
                error::told(error);
                0
            }
        }
    }

    /// Says how much is kept in memory. The library has memory of its own for that, whatever is handed over.
    fn setvbuf(file: *mut File, _memory: *mut c_char, how: c_int, bytes: usize) -> c_int {
        /// More than this makes nothing faster.
        const MOST_ROOM: usize = 1 << 20;
        // SAFETY: see above.
        let file = unsafe { &mut *file };
        let kept = match how {
            0 => Kept::Full,
            1 => Kept::Line,
            2 => Kept::Nothing,
            _ => return EOF,
        };
        // What was read already would be lost.
        if file.from < file.to || !file.flush() {
            return EOF;
        }
        file.kept = Some(kept);
        file.room = if bytes == 0 { USUAL_ROOM } else { bytes.min(MOST_ROOM) };
        file.memory = Vec::new();
        0
    }

    fn setbuf(file: *mut File, memory: *mut c_char) {
        let how = if memory.is_null() { Kept::Nothing } else { Kept::Full };
        // SAFETY: the caller's promise.
        unsafe { setvbuf(file, memory, how as c_int, 0) };
    }

    /// Reads things of `bytes` bytes, and answers how many whole ones there were.
    fn fread(to: *mut c_void, bytes: usize, count: usize, file: *mut File) -> usize {
        let Some(all) = bytes_of(bytes, count) else { return 0 };
        // SAFETY: see above.
        unsafe { (*file).read(core::slice::from_raw_parts_mut(to.cast(), all)) / bytes }
    }

    /// Writes things of `bytes` bytes, and answers how many whole ones have gone somewhere.
    fn fwrite(from: *const c_void, bytes: usize, count: usize, file: *mut File) -> usize {
        let Some(all) = bytes_of(bytes, count) else { return 0 };
        // SAFETY: see above.
        unsafe { (*file).write(core::slice::from_raw_parts(from.cast(), all)) / bytes }
    }

    fn fgetc(file: *mut File) -> c_int {
        // SAFETY: see above.
        unsafe { (*file).next() }.map_or(EOF, c_int::from)
    }

    fn getc(file: *mut File) -> c_int {
        // SAFETY: the caller's promise.
        unsafe { fgetc(file) }
    }

    fn getchar() -> c_int {
        // SAFETY: the input is always there.
        unsafe { fgetc(INPUT.place()) }
    }

    /// Puts a character back, to be read next. Eight have room if none was read before, C promises one.
    fn ungetc(character: c_int, file: *mut File) -> c_int {
        if character == EOF {
            return EOF;
        }
        // SAFETY: see above.
        let is_back = unsafe { (*file).put_back(character as u8) };
        if is_back { c_int::from(character as u8) } else { EOF }
    }

    /// Reads a line with its end, or as much of it as there is room for, and puts a zero byte behind it.
    fn fgets(to: *mut c_char, bytes: c_int, file: *mut File) -> *mut c_char {
        let Some(most) = usize::try_from(bytes).ok().and_then(|bytes| bytes.checked_sub(1)) else { return null_mut() };
        // SAFETY: see above; there is room for one byte more.
        unsafe {
            let file = &mut *file;
            let had_failed = core::mem::take(&mut file.has_failed);
            let count = file.line(core::slice::from_raw_parts_mut(to.cast(), most));
            let is_good = !file.has_failed && (count > 0 || most == 0);
            file.has_failed |= had_failed;
            if !is_good {
                return null_mut();
            }
            to.add(count).write(0);
        }
        to
    }

    fn fputc(character: c_int, file: *mut File) -> c_int {
        let byte = character as u8;
        // SAFETY: see above.
        if unsafe { (*file).put(&[byte]) } { byte.into() } else { EOF }
    }

    fn putc(character: c_int, file: *mut File) -> c_int {
        // SAFETY: the caller's promise.
        unsafe { fputc(character, file) }
    }

    fn putchar(character: c_int) -> c_int {
        // SAFETY: the output is always there.
        unsafe { fputc(character, output()) }
    }

    fn fputs(text: *const c_char, file: *mut File) -> c_int {
        // SAFETY: see above.
        answer(unsafe { (*file).put(text_at(text)) })
    }

    /// Writes a text and the end of a line to the output.
    fn puts(text: *const c_char) -> c_int {
        // SAFETY: the output is always there, and the text is the caller's promise.
        unsafe {
            let file = &mut *output();
            answer(file.put(text_at(text)) && file.put(b"\n"))
        }
    }

    fn fseek(file: *mut File, distance: i64, from: c_int) -> c_int {
        let Ok(from @ handle::FROM_START..=handle::FROM_END) = u32::try_from(from) else {
            error::set(EINVAL);
            return EOF;
        };
        // SAFETY: see above.
        answer(unsafe { (*file).seek(distance, from) })
    }

    fn ftell(file: *mut File) -> i64 {
        // SAFETY: see above.
        unsafe { (*file).place() }
    }

    /// Goes to the beginning, and forgets what went wrong.
    fn rewind(file: *mut File) {
        // SAFETY: see above.
        let file = unsafe { &mut *file };
        file.seek(0, handle::FROM_START);
        file.has_failed = false;
    }

    fn fgetpos(file: *mut File, place: *mut i64) -> c_int {
        // SAFETY: see above, and there is a `fpos_t` there.
        unsafe {
            let found = ftell(file);
            if found >= 0 {
                place.write(found);
            }
            answer(found >= 0)
        }
    }

    fn fsetpos(file: *mut File, place: *const i64) -> c_int {
        // SAFETY: the same.
        unsafe { answer((*file).seek(place.read(), handle::FROM_START)) }
    }

    fn feof(file: *mut File) -> c_int {
        // SAFETY: see above.
        unsafe { (*file).is_at_end }.into()
    }

    fn ferror(file: *mut File) -> c_int {
        // SAFETY: see above.
        unsafe { (*file).has_failed }.into()
    }

    fn clearerr(file: *mut File) {
        // SAFETY: see above.
        let file = unsafe { &mut *file };
        (file.is_at_end, file.has_failed) = (false, false);
    }

    /// Says what went wrong last, with a text of the program in front of it.
    fn perror(text: *const c_char) {
        // SAFETY: the caller's promise, and a text of ours.
        let (text, words) = unsafe { (if text.is_null() { b"" } else { text_at(text) }, text_at(error::describe(error::get()))) };
        // SAFETY: the file of the errors is always there.
        unsafe {
            (*ERRORS.place()).gather(|sink| {
                let is_good = (text.is_empty() || sink.put(text) && sink.put(b": ")) && sink.put(words) && sink.put(b"\n");
                answer(is_good)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use core::ffi::CStr;

    use super::*;
    use crate::error::{EBADF, EMFILE, ENOENT, ENOSPC};
    use crate::system::with;
    use crate::tests::Chance;

    /// The three handles of a program: what comes in, and what the other two are.
    fn begin(input: &[u8], input_kind: u32, output_kind: u32) {
        with(|system| {
            system.begin(input_kind, handle::READ, input);
            system.begin(output_kind, handle::WRITE, b"");
            system.begin(output_kind, handle::WRITE, b"");
        });
    }

    fn calls() -> usize {
        with(|system| core::mem::take(&mut system.calls))
    }

    fn text(name: &str) -> String {
        with(|system| system.text(name)).unwrap()
    }

    fn put(name: &str, contents: &str) {
        // SAFETY: texts, and a file that is open in between.
        unsafe {
            let file = fopen(std::ffi::CString::new(name).unwrap().as_ptr(), c"w".as_ptr());
            fwrite(contents.as_ptr().cast(), 1, contents.len(), file);
            assert_eq!(fclose(file), 0);
        }
    }

    /// The next line of a file.
    fn line(file: *mut File, bytes: c_int) -> Option<String> {
        let mut room = [1u8; 100];
        assert!(bytes as usize <= room.len());
        // SAFETY: an open file, and as much room as is said.
        let found = unsafe { fgets(room.as_mut_ptr().cast(), bytes, file) };
        (!found.is_null()).then(|| CStr::from_bytes_until_nul(&room).unwrap().to_str().unwrap().to_owned())
    }

    #[test]
    fn somebody_types_at_a_terminal_only() {
        // SAFETY: numbers, of handles or not.
        let asks = |handle| unsafe { (isatty(handle), error::get()) };
        begin(b"", handle::TERMINAL, handle::WRITTEN);
        put("/a", "");
        // SAFETY: a text goes there.
        unsafe { fopen(c"/a".as_ptr(), c"r".as_ptr()) };
        error::set(0);
        assert_eq!(asks(0), (1, 0));
        // What is written goes to whoever reads it, and a file is a file.
        assert_eq!([asks(1), asks(3)], [(0, ENOTTY); 2]);
        assert_eq!([asks(9), asks(-1)], [(0, EBADF); 2]);
        with(|system| *system = Default::default());
        begin(b"", handle::PIPE, handle::PIPE);
        assert_eq!(asks(0), (0, ENOTTY));
    }

    #[test]
    fn a_file_is_written_and_read_again() {
        begin(b"", handle::FILE, handle::FILE);
        // SAFETY: here and in the other tests, the files are open, the texts end, and there is room for what is read.
        unsafe {
            let file = fopen(c"/Home/a".as_ptr(), c"w".as_ptr());
            assert_eq!(fputs(c"one\ntwo".as_ptr(), file), 0);
            assert_eq!(fputc(c_int::from(b'\n'), file), 10);
            assert_eq!(fwrite(c"abcdefgh".as_ptr().cast(), 2, 3, file), 3);
            // Nothing of it has gone to the system yet.
            assert_eq!(text("/Home/a"), "");
            assert_eq!(fflush(file), 0);
            assert_eq!(text("/Home/a"), "one\ntwo\nabcdef");
            assert_eq!(fgetc(file), EOF);
            assert_eq!(ferror(file), 1);
            assert_eq!(fclose(file), 0);

            let file = fopen(c"/Home/a".as_ptr(), c"rb".as_ptr());
            assert_eq!(line(file, 100).as_deref(), Some("one\n"));
            assert_eq!(line(file, 3).as_deref(), Some("tw"));
            assert_eq!(line(file, 1).as_deref(), Some(""));
            assert_eq!(line(file, 100).as_deref(), Some("o\n"));
            assert_eq!((feof(file), ftell(file)), (0, 8));
            assert_eq!(line(file, 100).as_deref(), Some("abcdef"));
            assert_eq!((line(file, 100), feof(file), ferror(file)), (None, 1, 0));
            assert_eq!(fputc(65, file), EOF);
            assert_eq!(ferror(file), 1);
            clearerr(file);
            assert_eq!((feof(file), ferror(file)), (0, 0));
            rewind(file);
            let mut pairs = [0u8; 12];
            assert_eq!(fread(pairs.as_mut_ptr().cast(), 4, 3, file), 3);
            assert_eq!(&pairs, b"one\ntwo\nabcd");
            // Two bytes are left, and those are no whole thing.
            assert_eq!((fread(pairs.as_mut_ptr().cast(), 4, 3, file), feof(file)), (0, 1));
            assert_eq!(fclose(file), 0);
        }
        assert_eq!(with(|system| system.open()), 3);
    }

    #[test]
    fn a_character_at_a_time_is_not_a_call_each() {
        begin(b"", handle::FILE, handle::FILE);
        // SAFETY: as above.
        unsafe {
            let file = fopen(c"/a".as_ptr(), c"w".as_ptr());
            for _ in 0..20_000 {
                fputc(120, file);
            }
            fclose(file);
            assert_eq!((calls(), text("/a").len()), (3, 20_000));
            let file = fopen(c"/a".as_ptr(), c"r".as_ptr());
            assert_eq!((0..).take_while(|_| fgetc(file) == 120).count(), 20_000);
            // The fourth one finds the end.
            assert_eq!(calls(), 4);
            fclose(file);
        }
    }

    #[test]
    fn output_goes_line_by_line_where_somebody_looks_on() {
        begin(b"yes\nno\n", handle::TERMINAL, handle::TERMINAL);
        let written = |handle| with(|system| system.written(handle));
        // SAFETY: as above.
        unsafe {
            fputs(c"one\ntwo".as_ptr(), output());
            assert_eq!(written(1), "one\n");
            // A question is seen before the answer is waited for.
            assert_eq!((getchar(), written(1).as_str()), (c_int::from(b'y'), "one\ntwo"));
            puts(c"!".as_ptr());
            assert_eq!(written(1), "one\ntwo!\n");
            // What goes to the errors goes at once, and in one piece.
            calls();
            crate::print::tests::ours_to_file()(ERRORS.place(), c"%d and %5s: %s".as_ptr(), 5i32, c"a".as_ptr(), c"b".as_ptr());
            assert_eq!((written(2).as_str(), calls()), ("5 and     a: b", 1));
            error::set(ENOENT);
            perror(c"/Home/x".as_ptr());
            assert_eq!((&written(2)[14..], calls()), ("/Home/x: No such file or directory\n", 1));
        }
        close_all();
        assert_eq!(with(|system| system.open()), 0);
    }

    #[test]
    fn output_into_a_file_waits_for_the_end() {
        begin(b"yes\n", handle::PIPE, handle::PIPE);
        // SAFETY: as above.
        unsafe {
            puts(c"one".as_ptr());
            assert_eq!(getchar(), c_int::from(b'y'));
            assert_eq!(with(|system| system.written(1)), "");
            // A pipe has no places.
            assert_eq!((fseek(INPUT.place(), 0, 0), error::get()), (EOF, ESPIPE));
            error::set(0);
            assert_eq!((ftell(output()), error::get()), (-1, ESPIPE));
            assert_eq!((fseek(output(), 0, 7), error::get()), (EOF, EINVAL));
        }
        let output = with(|system| system.contents(1));
        close_all();
        assert_eq!(*output.borrow(), b"one\n");
    }

    #[test]
    fn characters_can_be_put_back() {
        begin(b"", handle::FILE, handle::FILE);
        put("/a", "abc");
        // SAFETY: as above.
        unsafe {
            let file = fopen(c"/a".as_ptr(), c"r".as_ptr());
            // In front of the first one as well, where C has the program not ask for its place.
            assert_eq!(ungetc(c_int::from(b'X'), file), c_int::from(b'X'));
            assert_eq!(line(file, 100).as_deref(), Some("Xabc"));
            assert_eq!((fgetc(file), feof(file)), (EOF, 1));
            for byte in b"7654321" {
                assert_eq!(ungetc((*byte).into(), file), (*byte).into());
            }
            assert_eq!(feof(file), 0);
            assert_eq!(ungetc(EOF, file), EOF);
            assert_eq!(line(file, 100).as_deref(), Some("1234567"));
            assert_eq!(ungetc(255, file), 255);
            assert_eq!(fgetc(file), 255);
            fclose(file);
        }
    }

    #[test]
    fn a_full_disk_is_told() {
        begin(b"", handle::FILE, handle::FILE);
        // SAFETY: as above.
        unsafe {
            let file = fopen(c"/a".as_ptr(), c"w".as_ptr());
            with(|system| system.room = Some(5));
            // It is only seen when the bytes go to the disk.
            assert_eq!(fputs(c"abcdefgh".as_ptr(), file), 0);
            assert_eq!((fflush(file), error::get(), ferror(file)), (EOF, ENOSPC, 1));
            // They are not tried again: closing has nothing left to write.
            with(|system| system.room = None);
            assert_eq!((fclose(file), text("/a").as_str()), (0, "abcde"));

            let file = fopen(c"/a".as_ptr(), c"w".as_ptr());
            fputs(c"abc".as_ptr(), file);
            with(|system| system.room = Some(0));
            assert_eq!(fclose(file), EOF);
        }
        assert_eq!(with(|system| system.open()), 3);
    }

    #[test]
    fn what_a_file_is_opened_for_is_what_can_be_done() {
        begin(b"", handle::FILE, handle::FILE);
        put("/a", "Anna\n");
        // SAFETY: as above.
        unsafe {
            let open = |path: &CStr, mode: &CStr| fopen(path.as_ptr(), mode.as_ptr());
            assert_eq!((open(c"/b", c"r"), error::get()), (null_mut(), ENOENT));
            assert_eq!((open(c"/a", c"q"), error::get()), (null_mut(), EINVAL));
            assert!(open(c"/a", c"").is_null());
            assert_eq!((open(c"/a", c"wx"), error::get()), (null_mut(), error::EEXIST));
            assert_eq!(text("/a"), "Anna\n");
            let file = open(c"/b", c"w+x");
            fputs(c"new".as_ptr(), file);
            rewind(file);
            assert_eq!(line(file, 100).as_deref(), Some("new"));
            fclose(file);

            // What is added goes to the end, wherever the program is.
            let file = open(c"/a", c"a+");
            assert_eq!(line(file, 100).as_deref(), Some("Anna\n"));
            rewind(file);
            fputs(c"Bruno\n".as_ptr(), file);
            assert_eq!(ftell(file), 11);
            fclose(file);
            assert_eq!(text("/a"), "Anna\nBruno\n");
            // Whoever only adds is at the end from the start.
            let file = open(c"/a", c"a");
            assert_eq!(ftell(file), 11);
            fclose(file);

            let files: Vec<_> = (0..).map(|_| open(c"/a", c"r")).take_while(|file| !file.is_null()).collect();
            assert_eq!((files.len(), error::get()), (61, EMFILE));
            assert_eq!(fflush(null_mut()), 0);
            files.into_iter().for_each(|file| assert_eq!(fclose(file), 0));
        }
    }

    #[test]
    fn without_memory_no_file_is_opened_and_those_that_are_open_are_still_written() {
        begin(b"", handle::FILE, handle::FILE);
        // SAFETY: as above.
        unsafe {
            let file = fopen(c"/a".as_ptr(), c"w".as_ptr());
            fputs(c"kept".as_ptr(), file);
            with(|system| system.has_no_memory = true);
            assert_eq!((fopen(c"/a".as_ptr(), c"r".as_ptr()), error::get()), (null_mut(), error::ENOMEM));
            // What the system has opened for it is closed again.
            assert_eq!(with(|system| system.open()), 4);
        }
        close_all();
        assert_eq!((text("/a").as_str(), with(|system| system.open())), ("kept", 0));
    }

    /// The output can be a file that is read from as well, and that a line at a time.
    #[test]
    fn the_output_can_be_read_from_if_it_was_opened_for_that() {
        begin(b"", handle::FILE, handle::TERMINAL);
        // SAFETY: as above.
        unsafe {
            assert_eq!(freopen(c"/log".as_ptr(), c"w+".as_ptr(), output()), output());
            assert_eq!(setvbuf(output(), null_mut(), Kept::Line as c_int, 0), 0);
            fputs(c"one\ntwo".as_ptr(), output());
            assert_eq!(text("/log"), "one\n");
            rewind(output());
            assert_eq!((line(output(), 100).as_deref(), line(output(), 100).as_deref()), (Some("one\n"), Some("two")));
        }
        close_all();
    }

    #[test]
    fn a_file_can_take_the_place_of_the_output() {
        begin(b"", handle::FILE, handle::TERMINAL);
        let before = with(|system| system.contents(1));
        // SAFETY: as above.
        unsafe {
            fputs(c"before".as_ptr(), output());
            assert_eq!(freopen(c"/log".as_ptr(), c"w".as_ptr(), output()), output());
            puts(c"one\ntwo".as_ptr());
            fflush(output());
            assert_eq!((text("/log").as_str(), before.borrow().as_slice()), ("one\ntwo\n", b"before".as_slice()));
            assert_eq!((with(|system| system.written(1)).as_str(), with(|system| system.open())), ("one\ntwo\n", 3));
            assert_eq!((freopen(c"/x/".as_ptr(), c"r".as_ptr(), output()), error::get()), (null_mut(), error::EISDIR));
            // It is closed, and says so for each byte.
            assert_eq!((fputs(c"lost".as_ptr(), output()), error::get()), (EOF, error::EBADF));
        }
        assert_eq!(with(|system| system.open()), 2);
    }

    #[test]
    fn memory_of_any_size_or_none_makes_no_difference_but_for_the_calls() {
        begin(b"", handle::FILE, handle::FILE);
        for (how, bytes, wanted) in [(0, 0, 1), (0, 10, 4), (1, 100, 2), (2, 0, 10)] {
            // SAFETY: as above.
            unsafe {
                let file = fopen(c"/a".as_ptr(), c"w".as_ptr());
                assert_eq!(setvbuf(file, null_mut(), how, bytes), 0);
                assert_eq!(setvbuf(file, null_mut(), 7, bytes), EOF);
                calls();
                for part in [c"one\n", c"two", c"three\n", c"four", c"f", c"i", c"v", c"e", c"six", c"seven"] {
                    fputs(part.as_ptr(), file);
                }
                fclose(file);
            }
            assert_eq!((text("/a").as_str(), calls()), ("one\ntwothree\nfourfivesixseven", wanted + usize::from(how == 1)), "{how}");
        }
    }

    #[test]
    fn files_for_a_while_have_names_of_their_own_and_go() {
        begin(b"", handle::FILE, handle::FILE);
        // SAFETY: as above.
        unsafe {
            let (one, other) = (tmpfile(), tmpfile());
            fputs(c"one".as_ptr(), one);
            fputs(c"other".as_ptr(), other);
            rewind(one);
            assert_eq!(line(one, 100).as_deref(), Some("one"));
            assert_eq!(with(|system| system.files.len()), 2);
            assert!(with(|system| system.files.keys().all(|name| name.starts_with(TEMPORARY))));
            fclose(one);
            fclose(other);
            assert_eq!(with(|system| system.files.len()), 0);

            let mut room = [1u8; NAME_BYTES];
            assert_eq!(tmpnam(room.as_mut_ptr().cast()), room.as_mut_ptr().cast());
            assert_ne!(CStr::from_ptr(tmpnam(null_mut())), CStr::from_bytes_until_nul(&room).unwrap());
        }
    }

    #[test]
    fn files_are_renamed_and_removed() {
        begin(b"", handle::FILE, handle::FILE);
        put("/a", "Anna");
        // SAFETY: as above.
        unsafe {
            assert_eq!(rename(c"/a".as_ptr(), c"/b".as_ptr()), 0);
            assert_eq!(text("/b"), "Anna");
            assert_eq!((rename(c"/a".as_ptr(), c"/b".as_ptr()), error::get()), (EOF, ENOENT));
            assert_eq!((remove(c"/b".as_ptr()), remove(c"/b".as_ptr())), (0, EOF));
        }
    }

    #[test]
    fn a_command_is_read_from_or_written_to() {
        begin(b"", handle::FILE, handle::FILE);
        let open = with(|system| system.open());
        // SAFETY: as above.
        unsafe {
            // What it "writes" here is itself, and it "ends" with its length.
            let file = popen(c"echo Anna\necho Eve".as_ptr(), c"r".as_ptr());
            assert_eq!((line(file, 100).as_deref(), fputc(65, file)), (Some("echo Anna\n"), EOF));
            assert_eq!((line(file, 100).as_deref(), line(file, 100)), (Some("echo Eve"), None));
            assert_eq!(pclose(file), 18);

            let file = popen(c"sort".as_ptr(), c"w".as_ptr());
            let there = with(|system| system.contents((*file).handle));
            assert_eq!((fputs(c"Bruno\n".as_ptr(), file) >= 0, there.borrow().len()), (true, 0));
            assert_eq!((pclose(file), there.borrow().as_slice()), (4, &b"Bruno\n"[..]));

            // It is a file like any other, also for whoever closes it so, and nothing else is a command.
            assert_eq!(fclose(popen(c"dir".as_ptr(), c"r".as_ptr())), 0);
            let file = tmpfile();
            assert_eq!((pclose(file), error::get()), (-1, EINVAL));
            assert_eq!(fclose(file), 0);
            for mode in [c"r+", c"", c"x"] {
                assert_eq!((popen(c"dir".as_ptr(), mode.as_ptr()).is_null(), error::get()), (true, EINVAL));
            }
            assert!(popen(c"\xFF".as_ptr(), c"r".as_ptr()).is_null());
        }
        assert_eq!(with(|system| system.open()), open);
    }

    /// Reading, writing and going elsewhere in any order, next to a row of bytes that is known to be right.
    #[test]
    fn any_order_of_reading_writing_and_going_elsewhere_is_right() {
        for turn in 0..400 {
            let mut chance = Chance(turn);
            begin(b"", handle::FILE, handle::FILE);
            put("/a", &"abcdefghij\n".repeat(chance.below(8) as usize));
            let appends = chance.below(3) == 0;
            with(|system| system.at_once = (turn % 4 == 0).then_some(3));
            // SAFETY: as above.
            unsafe {
                let file = fopen(c"/a".as_ptr(), if appends { c"a+" } else { c"r+" }.as_ptr());
                setvbuf(file, null_mut(), chance.below(3) as c_int, 1 + chance.below(30) as usize);
                let mut contents = text("/a").into_bytes();
                let mut place = 0;
                for _ in 0..200 {
                    let rest = contents.get(place..).unwrap_or(&[]);
                    match chance.below(9) {
                        0 | 1 => {
                            let mut room = vec![0u8; chance.below(40) as usize];
                            let count = fread(room.as_mut_ptr().cast(), 1, room.len(), file);
                            assert_eq!(room[..count], rest[..room.len().min(rest.len())]);
                            place += count;
                        }
                        2 => {
                            let found = fgetc(file);
                            assert_eq!(found, rest.first().map_or(EOF, |byte| (*byte).into()));
                            if found != EOF {
                                place += 1;
                                if chance.below(2) == 0 {
                                    assert_eq!(ungetc(found, file), found);
                                    place -= 1;
                                }
                            }
                        }
                        3 => {
                            let end = rest.iter().position(|byte| *byte == b'\n').map_or(rest.len(), |at| at + 1).min(19);
                            let found = line(file, 20);
                            // Behind a zero byte, which stands where nobody has written, C sees nothing of a line.
                            let seen = rest[..end].split(|byte| *byte == 0).next().unwrap_or(&[]);
                            assert_eq!(found.as_deref().unwrap_or("").as_bytes(), seen);
                            place += end;
                        }
                        4 | 5 => {
                            let new = vec![b'0' + chance.below(10) as u8; chance.below(40) as usize];
                            assert_eq!(fwrite(new.as_ptr().cast(), 1, new.len(), file), new.len());
                            if appends && !new.is_empty() {
                                place = contents.len();
                            }
                            if !new.is_empty() {
                                contents.resize(contents.len().max(place + new.len()), 0);
                                contents[place..place + new.len()].copy_from_slice(&new);
                            }
                            place += new.len();
                        }
                        6 => {
                            let from = chance.below(3) as c_int;
                            let wanted = chance.below(contents.len() as u64 + 5) as usize;
                            let start = [0, place, contents.len()][from as usize];
                            assert_eq!(fseek(file, wanted as i64 - start as i64, from), 0);
                            place = wanted;
                        }
                        7 => assert_eq!(ftell(file), place as i64),
                        _ => {
                            assert_eq!(fflush(file), 0);
                            assert_eq!(text("/a").as_bytes(), contents);
                        }
                    }
                    assert_eq!(ferror(file), 0);
                }
                assert_eq!(fclose(file), 0);
                assert_eq!(text("/a").as_bytes(), contents, "{turn}");
            }
            with(|system| *system = Default::default());
        }
    }
}
