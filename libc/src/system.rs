//! What the library asks of the system: memory, and files by the numbers of handles, which the SDK
//! keeps inside of its types. In C a file that nobody has closed stays open, whoever forgets it.

#[cfg(not(test))]
pub use real::*;
#[cfg(test)]
pub use played::*;

#[cfg(not(test))]
mod real {
    use alloc::alloc::{Layout, alloc};
    use core::ptr::NonNull;

    pub use duffos_sdk::mem::PAGE_BYTES;

    use duffos_sdk::abi::{FOREVER, HandleState, call, handle};
    pub use duffos_sdk::process::Child;
    use duffos_sdk::process::{self, Command, Exit};
    use duffos_sdk::stream::{self, Stream};
    use duffos_sdk::time::TimeZone;
    use duffos_sdk::{Error, fs, io, mem, random, sys, time as clock};

    /// The program that runs a command.
    const PROMPT: &str = "/System/Apps/prompt.app";
    /// What a shell says of a program that somebody or something has ended: 128 and the number of a signal.
    const KILLED: i32 = 128 + 9;
    const FAULTED: i32 = 128 + 11;

    /// Whole pages of memory. Nothing if the program has as much as it may have.
    pub fn pages(bytes: usize) -> Option<NonNull<u8>> {
        mem::map(bytes).ok()
    }

    /// Gives them back.
    ///
    /// # Safety
    ///
    /// They came from [`pages`], all of them at once, and nobody uses them any more.
    pub unsafe fn give_pages_back(pages: NonNull<u8>, bytes: usize) {
        // SAFETY: the caller's promise. The system refuses only what it has not handed out.
        let _ = unsafe { mem::unmap(pages, bytes) };
    }

    /// Memory of this layout with anything in it, from the allocator of the SDK, for the library itself. No address if there is none.
    ///
    /// # Safety
    ///
    /// The layout has a size.
    pub unsafe fn memory(layout: Layout) -> *mut u8 {
        // SAFETY: the caller's promise.
        unsafe { alloc(layout) }
    }

    /// Opens a file and answers with its handle.
    pub fn open(path: &str, flags: u32) -> Result<u32, Error> {
        let (path_at, path_len) = sys::span(path.as_bytes());
        // SAFETY: the kernel only reads the path.
        unsafe { sys::ask(call::FILE_OPEN, [path_at, path_len, flags.into(), 0, 0, 0]) }.map(|handle| handle as u32)
    }

    /// Reads from where the handle is. Zero is the end.
    pub fn read(handle: u32, buffer: &mut [u8]) -> Result<usize, Error> {
        let (buffer_at, buffer_len) = sys::span_mut(buffer);
        let arguments = [handle.into(), buffer_at, buffer_len, handle::CURRENT, FOREVER, 0];
        // SAFETY: the kernel writes at most `buffer_len` bytes to the buffer, which the caller lent for it.
        unsafe { sys::ask(call::HANDLE_READ, arguments) }.map(|count| count as usize)
    }

    /// Writes where the handle is, and answers how many of the bytes were taken.
    pub fn write(handle: u32, data: &[u8]) -> Result<usize, Error> {
        let (data_at, data_len) = sys::span(data);
        // SAFETY: the kernel only reads the data.
        unsafe { sys::ask(call::HANDLE_WRITE, [handle.into(), data_at, data_len, handle::CURRENT, FOREVER, 0]) }
            .map(|count| count as usize)
    }

    /// Goes to another place and answers where that is.
    pub fn seek(handle: u32, distance: i64, from: u32) -> Result<u64, Error> {
        sys::ask_plain(call::HANDLE_SEEK, [handle.into(), distance as u64, from.into(), 0, 0, 0])
    }

    /// What stands behind the handle, as `duffos_abi::handle` counts it.
    pub fn kind(handle: u32) -> Result<u32, Error> {
        let mut state = HandleState::default();
        let (state_at, state_len) = ((&raw mut state) as u64, size_of::<HandleState>() as u64);
        // SAFETY: the kernel writes at most one `HandleState` to the address, which is that of one of
        // this function's.
        unsafe { sys::ask(call::HANDLE_STATE, [handle.into(), state_at, state_len, 0, 0, 0]) }.map(|_| state.kind)
    }

    pub fn close(handle: u32) -> Result<(), Error> {
        sys::ask_plain(call::HANDLE_CLOSE, [handle.into(), 0, 0, 0, 0, 0]).map(|_| ())
    }

    /// Has the number `place` stand for what is behind `handle` now, and closes that one and what `place` stood for.
    pub fn put_in_place(handle: u32, place: u32) -> Result<(), Error> {
        if handle == place {
            return Ok(());
        }
        sys::ask_plain(call::HANDLE_COPY, [handle.into(), place.into(), 0, 0, 0, 0])?;
        close(handle)
    }

    pub fn remove(path: &str) -> Result<(), Error> {
        fs::remove(path)
    }

    /// Gives a file or a folder another name. A file that has the name already goes, as C programs
    /// that come from elsewhere count on.
    pub fn rename(from: &str, to: &str) -> Result<(), Error> {
        match fs::rename(from, to) {
            Err(Error::AlreadyExists) => fs::replace(from, to),
            other => other,
        }
    }

    /// A number that nobody can guess, for the name of a file in the folder that everybody has.
    pub fn any_number() -> Result<u64, Error> {
        let mut bytes = [0; 8];
        random::fill(&mut bytes)?;
        Ok(u64::from_le_bytes(bytes))
    }

    pub fn has_prompt() -> bool {
        fs::exists(PROMPT)
    }

    /// Has the Command Prompt run this line, and waits for the code that it ends with.
    pub fn run_prompt(line: &str) -> Result<i32, Error> {
        let (input, output, errors) = (io::stdin(), io::stdout(), io::stderr());
        ending(Command::new(PROMPT).args(&["-c", line]).stdin(&input).stdout(&output).stderr(&errors).start()?)
    }

    /// Has it run this line while this program goes on, which has one end of a pipe: with `is_read` what the line writes can be
    /// read from the handle, and otherwise what is written there is what the line reads. The rest is as with [`run_prompt`].
    pub fn begin_prompt(line: &str, is_read: bool) -> Result<(Child, u32), Error> {
        let (reader, writer) = stream::pipe()?;
        let (input, output, errors) = (io::stdin(), io::stdout(), io::stderr());
        let prompt = Command::new(PROMPT).args(&["-c", line]).stderr(&errors);
        let child = match is_read {
            true => prompt.stdin(&input).stdout(&writer).start()?,
            false => prompt.stdin(&reader).stdout(&output).start()?,
        };
        // One end stays open here. The other one goes, or nobody would ever come to the end of the pipe.
        if is_read {
            Ok((child, core::mem::ManuallyDrop::new(reader).handle()))
        } else {
            Ok((child, core::mem::ManuallyDrop::new(writer).handle()))
        }
    }

    /// Waits until a program is over, and answers as a shell does with the code that it ended with.
    pub fn ending(child: Child) -> Result<i32, Error> {
        Ok(match child.wait()? {
            Exit::Exited(code) => code,
            Exit::Killed => KILLED,
            Exit::Faulted(_) => FAULTED,
        })
    }

    pub fn exit(code: i32) -> ! {
        process::exit(code)
    }

    /// Milliseconds since the system has started.
    pub fn uptime_ms() -> u64 {
        clock::uptime_ms()
    }

    /// Seconds since the start of 1970, in universal time.
    pub fn utc() -> Option<u64> {
        clock::utc()
    }

    /// What the clock goes by where the user lives.
    pub fn zone() -> TimeZone {
        clock::time_zone()
    }
}

/// The same with files that are in the memory of a test. Each test has its own.
#[cfg(test)]
mod played {
    use std::alloc::{Layout, alloc, dealloc};
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::ptr::NonNull;
    use std::rc::Rc;

    use duffos_sdk::Error;
    use duffos_sdk::abi::handle;
    use duffos_sdk::time::TimeZone;

    #[derive(Default)]
    pub struct System {
        pub files: BTreeMap<String, Rc<RefCell<Vec<u8>>>>,
        handles: Vec<Option<Handle>>,
        /// How often something was read or written.
        pub calls: usize,
        /// The disk is full when it has so many bytes more.
        pub room: Option<usize>,
        /// The most that is read or written at a time.
        pub at_once: Option<usize>,
        /// Nobody gets any more memory.
        pub has_no_memory: bool,
        /// The pages that somebody has: where, and how many bytes.
        pub pages: BTreeMap<usize, usize>,
        /// Nobody gets more pages than this at a time.
        pub most_bytes: Option<usize>,
        numbers: u64,
        pub now_ms: u64,
        pub zone: TimeZone,
    }

    struct Handle {
        contents: Rc<RefCell<Vec<u8>>>,
        name: String,
        flags: u32,
        kind: u32,
        place: usize,
    }

    std::thread_local! {
        static SYSTEM: RefCell<System> = RefCell::default();
    }

    /// Lets a test look at the system, and prepare it.
    pub fn with<R>(f: impl FnOnce(&mut System) -> R) -> R {
        SYSTEM.with_borrow_mut(f)
    }

    impl System {
        fn add(&mut self, handle: Handle) -> u32 {
            let free = self.handles.iter().position(Option::is_none).unwrap_or(self.handles.len());
            if free == self.handles.len() {
                self.handles.push(None);
            }
            self.handles[free] = Some(handle);
            free as u32
        }

        /// The next handle of the three that a program has from the start.
        pub fn begin(&mut self, kind: u32, flags: u32, contents: &[u8]) {
            let contents = Rc::new(RefCell::new(contents.to_vec()));
            self.add(Handle { contents, name: String::new(), flags, kind, place: 0 });
        }

        /// What is behind a handle, also when that is closed.
        pub fn contents(&self, handle: u32) -> Rc<RefCell<Vec<u8>>> {
            self.handles[handle as usize].as_ref().unwrap().contents.clone()
        }

        /// What was written to a handle, or what the file behind it holds.
        pub fn written(&self, handle: u32) -> String {
            String::from_utf8(self.contents(handle).borrow().clone()).unwrap()
        }

        pub fn text(&self, name: &str) -> Option<String> {
            Some(String::from_utf8(self.files.get(name)?.borrow().clone()).unwrap())
        }

        /// How many handles are open.
        pub fn open(&self) -> usize {
            self.handles.iter().flatten().count()
        }

        fn at(&mut self, handle: u32) -> Result<&mut Handle, Error> {
            self.handles.get_mut(handle as usize).and_then(Option::as_mut).ok_or(Error::BadHandle)
        }
    }

    pub const PAGE_BYTES: usize = 4096;

    /// How pages lie in memory. A size that is too large for that is one that nobody has asked for.
    fn whole(bytes: usize) -> Layout {
        assert!(bytes > 0 && bytes.is_multiple_of(PAGE_BYTES));
        Layout::from_size_align(bytes, PAGE_BYTES).unwrap()
    }

    pub fn pages(bytes: usize) -> Option<NonNull<u8>> {
        with(|system| {
            let there = system.pages.values().sum::<usize>().checked_add(bytes)?;
            if system.has_no_memory || system.most_bytes.is_some_and(|most| there > most) || bytes > 1 << 40 {
                return None;
            }
            // SAFETY: there is at least one page. What is in it is not zero, although it is when it comes from the system.
            let pages = NonNull::new(unsafe { alloc(whole(bytes)) })?;
            unsafe { pages.write_bytes(0xA5, bytes) };
            system.pages.insert(pages.as_ptr().expose_provenance(), bytes);
            Some(pages)
        })
    }

    /// # Safety
    ///
    /// They came from [`pages`], all of them at once, and nobody uses them any more.
    pub unsafe fn give_pages_back(pages: NonNull<u8>, bytes: usize) {
        assert_eq!(with(|system| system.pages.remove(&pages.as_ptr().addr())), Some(bytes));
        // SAFETY: the caller's promise.
        unsafe { dealloc(pages.as_ptr(), whole(bytes)) }
    }

    /// # Safety
    ///
    /// The layout has a size.
    pub unsafe fn memory(layout: Layout) -> *mut u8 {
        // SAFETY: the caller's promise.
        if with(|system| system.has_no_memory) { std::ptr::null_mut() } else { unsafe { alloc(layout) } }
    }

    pub fn open(path: &str, flags: u32) -> Result<u32, Error> {
        with(|system| {
            let is_there = system.files.contains_key(path);
            match () {
                () if path.ends_with('/') => return Err(Error::IsAFolder),
                () if is_there && flags & handle::NEW != 0 => return Err(Error::AlreadyExists),
                () if !is_there && flags & (handle::NEW | handle::CREATE) == 0 => return Err(Error::NotFound),
                () if system.open() >= handle::MAX_HANDLES as usize => return Err(Error::TooManyOpen),
                () => {}
            }
            let contents = system.files.entry(path.into()).or_default().clone();
            if flags & handle::EMPTY != 0 {
                contents.borrow_mut().clear();
            }
            Ok(system.add(Handle { contents, name: path.into(), flags, kind: handle::FILE, place: 0 }))
        })
    }

    pub fn read(handle: u32, buffer: &mut [u8]) -> Result<usize, Error> {
        with(|system| {
            system.calls += 1;
            let at_once = system.at_once.unwrap_or(usize::MAX);
            let open = system.at(handle)?;
            if open.flags & handle::READ == 0 {
                return Err(Error::BadHandle);
            }
            let contents = open.contents.borrow();
            let rest = &contents[open.place.min(contents.len())..];
            let mut count = rest.len().min(buffer.len()).min(at_once);
            if open.kind == handle::TERMINAL {
                // A line at a time.
                count = rest[..count].iter().position(|byte| *byte == b'\n').map_or(count, |end| end + 1);
            }
            buffer[..count].copy_from_slice(&rest[..count]);
            open.place += count;
            Ok(count)
        })
    }

    pub fn write(handle: u32, data: &[u8]) -> Result<usize, Error> {
        with(|system| {
            system.calls += 1;
            let count = data.len().min(system.at_once.unwrap_or(usize::MAX)).min(system.room.unwrap_or(usize::MAX));
            let open = system.at(handle)?;
            if open.flags & handle::WRITE == 0 {
                return Err(Error::BadHandle);
            }
            if count == 0 && !data.is_empty() {
                return Err(Error::NoSpace);
            }
            let mut contents = open.contents.borrow_mut();
            if open.flags & handle::APPEND != 0 || open.kind != handle::FILE {
                open.place = contents.len();
            }
            let end = open.place + count;
            if contents.len() < end {
                contents.resize(end, 0);
            }
            contents[open.place..end].copy_from_slice(&data[..count]);
            open.place = end;
            drop(contents);
            if let Some(room) = &mut system.room {
                *room -= count;
            }
            Ok(count)
        })
    }

    pub fn seek(handle: u32, distance: i64, from: u32) -> Result<u64, Error> {
        with(|system| {
            let open = system.at(handle)?;
            if open.kind != handle::FILE {
                return Err(Error::BadArgument);
            }
            let start = match from {
                handle::FROM_START => 0,
                handle::FROM_HERE => open.place,
                _ => open.contents.borrow().len(),
            };
            let place = (start as i64).checked_add(distance).ok_or(Error::BadArgument)?;
            open.place = usize::try_from(place).map_err(|_| Error::BadArgument)?;
            Ok(open.place as u64)
        })
    }

    pub fn kind(handle: u32) -> Result<u32, Error> {
        with(|system| system.at(handle).map(|open| open.kind))
    }

    pub fn close(handle: u32) -> Result<(), Error> {
        with(|system| {
            let closed = system.handles.get_mut(handle as usize).and_then(Option::take).ok_or(Error::BadHandle)?;
            if closed.flags & handle::REMOVE_WHEN_CLOSED != 0 {
                system.files.remove(&closed.name);
            }
            Ok(())
        })
    }

    pub fn put_in_place(handle: u32, place: u32) -> Result<(), Error> {
        with(|system| {
            let moved = system.handles.get_mut(handle as usize).and_then(Option::take).ok_or(Error::BadHandle)?;
            *system.handles.get_mut(place as usize).ok_or(Error::BadHandle)? = Some(moved);
            Ok(())
        })
    }

    pub fn remove(path: &str) -> Result<(), Error> {
        with(|system| system.files.remove(path).map(|_| ()).ok_or(Error::NotFound))
    }

    pub fn rename(from: &str, to: &str) -> Result<(), Error> {
        with(|system| {
            let file = system.files.remove(from).ok_or(Error::NotFound)?;
            system.files.insert(to.into(), file);
            Ok(())
        })
    }

    pub fn any_number() -> Result<u64, Error> {
        with(|system| {
            system.numbers += 1;
            Ok(system.numbers)
        })
    }

    pub fn has_prompt() -> bool {
        true
    }

    /// The command goes to where the output goes, and what it says of its end is its length.
    pub fn run_prompt(line: &str) -> Result<i32, Error> {
        write(handle::OUTPUT, line.as_bytes()).map(|count| count as i32)
    }

    /// Leaves the part of the test that [`ends`] was given.
    pub fn exit(code: i32) -> ! {
        std::panic::resume_unwind(Box::new(Ended(code)))
    }

    /// A program that was started, and has ended with this code.
    pub struct Child(i32);

    /// The same, but the command is what can be read from the handle, or something else is written there.
    pub fn begin_prompt(line: &str, is_read: bool) -> Result<(Child, u32), Error> {
        let (contents, flags) = if is_read { (line.as_bytes(), handle::READ) } else { (&b""[..], handle::WRITE) };
        let contents = Rc::new(RefCell::new(contents.to_vec()));
        let handle = with(|system| system.add(Handle { contents, name: String::new(), flags, kind: handle::PIPE, place: 0 }));
        Ok((Child(line.len() as i32), handle))
    }

    pub fn ending(child: Child) -> Result<i32, Error> {
        Ok(child.0)
    }

    struct Ended(i32);

    /// Runs something that ends the program, and says with which code. No function that is made for C can stand between
    /// the two: nothing can be left through those like that.
    pub fn ends<R>(f: impl FnOnce() -> R) -> i32 {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
            Ok(_) => panic!("the program goes on"),
            Err(why) => match why.downcast::<Ended>() {
                Ok(ended) => ended.0,
                Err(why) => std::panic::resume_unwind(why),
            },
        }
    }

    pub fn uptime_ms() -> u64 {
        with(|system| system.now_ms)
    }

    pub fn utc() -> Option<u64> {
        Some(1_000_000_000 + uptime_ms() / 1000)
    }

    pub fn zone() -> TimeZone {
        with(|system| system.zone)
    }
}
