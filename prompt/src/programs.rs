//! What the shell reads from and writes to on this system, and the programs
//! that it has started: pipes, files, the streams of this program, and what
//! another one writes for the window.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use duffos_sdk::fs::File;
use duffos_sdk::io::{self, Stdin, Written};
use duffos_sdk::poll::{self, Awaited, Wait};
use duffos_sdk::process::{self, Child, Command, Exit};
use duffos_sdk::stream::{self, Reader, Stream as _, Writer};
use duffos_sdk::Error;
use duffos_sdk::abi::poll::PROGRAM;
use duffos_shell::editor::LineEditor;
use duffos_shell::{Await, Passed, ProgramEnd, Reads, Start, Started, Stream, Writes};

/// How long the prompt waits for the memory of a program that is over, in
/// milliseconds. It is back in a moment.
const ENDING_WAIT_MS: u64 = 50;
/// More than this the system keeps of nothing that a program writes for this one.
const MOST_LEFT_BYTES: usize = 64 * 1024;
/// What something is that can be waited for, and its number.
type Id = (u32, u32);

/// Something to be waited for that is known by its number.
pub struct Known(Id);

impl Known {
    /// The number of what the shell waits for.
    pub fn of(what: &Await) -> Self {
        match what {
            Await::Read(stream) | Await::Write(stream) | Await::Question(stream) => Self(stream.id()),
            Await::End(program) => Self((PROGRAM, *program)),
        }
    }
}

impl Awaited for Known {
    fn place(&self) -> Id {
        self.0
    }
}

/// A handle that a program is given.
struct Handle(u32);

impl stream::Stream for Handle {
    fn handle(&self) -> u32 {
        self.0
    }
}

/// Something that is open.
pub enum Open {
    Reads(Reader),
    Writes(Writer),
    File(File),
    /// What this program was given itself.
    Input(Stdin),
    Output(Written),
}

impl Open {
    pub fn shared(self) -> Rc<dyn Stream> {
        Rc::new(self)
    }

    /// The three streams that this program was given.
    pub fn own() -> [Rc<dyn Stream>; 3] {
        [Open::Input(io::stdin()), Open::Output(io::stdout()), Open::Output(io::stderr())].map(Open::shared)
    }
}

/// What came of a call that waits for nothing. Zero bytes are the end where
/// somebody reads, and no room where somebody writes.
fn passed(result: Result<usize, Error>, zero: Passed) -> Passed {
    match result {
        Ok(0) => zero,
        Ok(count) => Passed::Bytes(count),
        Err(Error::TimedOut) => Passed::Nothing,
        Err(_) => Passed::Over,
    }
}

impl Stream for Open {
    fn id(&self) -> Id {
        match self {
            Open::Reads(end) => end.place(),
            Open::Writes(end) => end.place(),
            Open::File(file) => file.place(),
            Open::Input(input) => input.place(),
            Open::Output(output) => output.place(),
        }
    }

    fn read(&self, buffer: &mut [u8]) -> Passed {
        let read = match self {
            Open::Reads(end) => end.read_timeout(buffer, 0),
            Open::Input(input) => input.read_timeout(buffer, 0),
            Open::File(file) => file.read(buffer),
            Open::Writes(_) | Open::Output(_) => Err(Error::BadHandle),
        };
        passed(read, Passed::Over)
    }

    fn write(&self, data: &[u8]) -> Passed {
        let written = match self {
            Open::Writes(end) => end.write_timeout(data, 0),
            Open::Output(output) => output.write_timeout(data, 0),
            Open::File(file) => file.write(data),
            Open::Reads(_) | Open::Input(_) => Err(Error::BadHandle),
        };
        passed(written, Passed::Nothing)
    }

    fn place(&self) -> Option<u64> {
        match self {
            Open::File(file) => file.state().ok().map(|state| state.position),
            _ => None,
        }
    }

    fn is_a_pipe(&self) -> bool {
        match self {
            Open::Reads(_) | Open::Writes(_) => true,
            Open::Output(output) => output.is_a_pipe(),
            Open::File(_) | Open::Input(_) => false,
        }
    }
}

/// A program that was started, and what it writes that is shown to the user.
struct Running {
    child: Child,
    /// What was left of that when the program was over, and how much of it was
    /// read. `None`: the system still has it.
    left: RefCell<Option<(Vec<u8>, usize)>>,
}

impl Running {
    /// Takes over what the system has, which forgets it with the program. If that has left another
    /// one behind that goes on writing, there would be no end of it.
    fn take_the_rest(&self) {
        let mut rest = Vec::new();
        let mut buffer = [0; 1024];
        while rest.len() < MOST_LEFT_BYTES
            && let Ok(Some(count @ 1..)) = self.child.read_output(&mut buffer, 0)
        {
            rest.extend_from_slice(&buffer[..count]);
        }
        *self.left.borrow_mut() = Some((rest, 0));
    }
}

impl Stream for Running {
    fn id(&self) -> Id {
        self.child.place()
    }

    fn read(&self, buffer: &mut [u8]) -> Passed {
        if let Some((rest, at)) = &mut *self.left.borrow_mut() {
            let count = (rest.len() - *at).min(buffer.len());
            buffer[..count].copy_from_slice(&rest[*at..*at + count]);
            *at += count;
            return passed(Ok(count), Passed::Over);
        }
        match self.child.read_output(buffer, 0) {
            Ok(Some(count)) => passed(Ok(count), Passed::Nothing),
            Ok(None) | Err(_) => Passed::Over,
        }
    }

    fn write(&self, _: &[u8]) -> Passed {
        Passed::Over
    }
}

/// The line that the user types for a program.
pub struct Typing {
    /// The number of the program.
    pub program: u32,
    /// What it reads goes in here. `None` once nothing more comes, or it does not read any more.
    pub input: Option<Writer>,
    /// The line, and those that were before.
    pub editor: LineEditor,
    /// The program wants to read, and somebody can type a line for it.
    pub is_wanted: bool,
}

/// The programs that this one has started and that are not over.
#[derive(Default)]
pub struct Programs {
    running: Vec<Rc<Running>>,
    /// The one that reads what the user types, if there is one.
    pub typing: Option<Typing>,
}

impl Programs {
    pub fn start(&mut self, start: &Start<'_>) -> Result<Started, String> {
        let arguments: Vec<&str> = start.arguments.iter().map(String::as_str).collect();
        let mut command = Command::new(start.path).args(&arguments).folder(start.folder).env_clear();
        for (name, value) in start.variables {
            command = command.env(name, value);
        }
        // Everything typed so far was meant for the prompt; Ctrl+C from
        // here on is meant for the program.
        let mut terminal = None;
        let handle = |stream: &Rc<dyn Stream>| Some(Handle(stream.id().1));
        let input = match &start.input {
            Reads::Nothing => None,
            Reads::Typed => {
                let (reader, writer) = stream::terminal().map_err(process::describe)?;
                let given = Some(Handle(reader.handle()));
                // The end that the program reads from is closed here once it has started.
                terminal = Some((reader, writer));
                given
            }
            Reads::From(stream) => handle(stream),
        };
        let to = |writes: &Writes| match writes {
            Writes::Nowhere | Writes::Shown => None,
            Writes::To(stream) => handle(stream),
        };
        let (mut output, mut errors) = (to(&start.output), to(&start.errors));
        let mut own_pipe = None;
        let is_shown = matches!(start.output, Writes::Shown) || matches!(start.errors, Writes::Shown);
        let is_lost = matches!(start.output, Writes::Nowhere) || matches!(start.errors, Writes::Nowhere);
        if is_shown && is_lost {
            // What the system keeps for this program is all that has no handle, and one of the two is
            // not for the user.
            let (reader, writer) = stream::pipe().map_err(process::describe)?;
            let place = if matches!(start.output, Writes::Shown) { &mut output } else { &mut errors };
            *place = Some(Handle(writer.handle()));
            own_pipe = Some((reader, writer));
        }
        if let Some(input) = &input {
            command = command.stdin(input);
        }
        if let Some(output) = &output {
            command = command.stdout(output);
        }
        if let Some(errors) = &errors {
            command = command.stderr(errors);
        }
        let is_captured = is_shown && own_pipe.is_none();
        if is_captured {
            command = command.capture();
        }
        let child = command.start().map_err(process::describe)?;
        let program = child.id();
        if let Some((_, writer)) = terminal {
            self.typing = Some(Typing { program, input: Some(writer), editor: LineEditor::new(), is_wanted: false });
        }
        let running = Rc::new(Running { child, left: RefCell::new(None) });
        self.running.push(running.clone());
        let shown = match own_pipe {
            Some((reader, _)) => Some(Open::Reads(reader).shared()),
            None => is_captured.then_some(running as Rc<dyn Stream>),
        };
        Ok(Started { program, shown })
    }

    /// How a program has ended, or `None` as long as it runs. The answer comes when its memory is back: what
    /// is typed next finds the system as it was before.
    pub fn how_it_ended(&mut self, program: u32) -> Option<ProgramEnd> {
        let Some(place) = self.running.iter().position(|running| running.child.id() == program) else {
            return Some(ProgramEnd::Killed);
        };
        let running = &self.running[place];
        if !is_over(running.child.place()) {
            return None;
        }
        if running.left.borrow().is_none() {
            running.take_the_rest();
        }
        let end = match running.child.wait_timeout(ENDING_WAIT_MS) {
            Ok(None) => return None,
            Ok(Some(Exit::Exited(code))) => ProgramEnd::Exited(code),
            Ok(Some(Exit::Faulted(reason))) => ProgramEnd::Faulted(reason),
            Ok(Some(Exit::Killed)) | Err(_) => ProgramEnd::Killed,
        };
        self.running.remove(place);
        Some(end)
    }

    pub fn end(&self, program: u32) {
        if let Some(running) = self.running.iter().find(|running| running.child.id() == program) {
            let _ = running.child.kill();
        }
    }
}

/// Whether a program has ended, though its memory may not be back yet.
fn is_over(program: Id) -> bool {
    let known = Known(program);
    let mut things = [Wait::for_the_end(&known)];
    poll::wait(&mut things, 0).is_ok() && things[0].has_ended()
}
