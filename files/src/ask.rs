//! A question in a window of its own.
//!
//! A program asks in its own window where it has one. The Desktop has
//! none that could hold a question: what it draws lies behind every window.
//! It starts the program Message instead, which shows the question in a
//! window of its own and ends with the number of the button as its code.
//! The one who asked goes on with its work and looks now and then whether
//! there is an answer ([`Question::answer`]).
//!
//! Both sides of that are here: how Message is started, and what its code
//! means.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::process::{self, Child, Exit};
use duffos_sdk::programs;

/// The id of the program that shows the question.
pub const PROGRAM: &str = "message";
/// The code Message ends with when the first button was chosen; the
/// second button is one more, and so on. Codes below it are those of a
/// program that could not do its work.
pub const FIRST_CODE: i32 = 10;
/// The most buttons a question can have.
pub const MAX_BUTTONS: usize = 3;
/// The argument that makes Message show the sign for something that went
/// wrong or cannot be undone.
pub const WARNING: &str = "--warning";

/// The code Message ends with for the button with this number.
pub fn code_of(button: usize) -> i32 {
    FIRST_CODE + button as i32
}

/// A question that is on the screen.
pub struct Question {
    child: Child,
    buttons: usize,
}

/// Why a question could not be asked, in the words of the system.
pub type NotAsked = String;

/// Shows a question, or with one button something the user has to know.
/// The first button is the one Enter chooses; the last one changes
/// nothing, and it is the answer whenever nobody gave one.
pub fn ask(title: &str, text: &str, buttons: &[&str], warning: bool) -> Result<Question, NotAsked> {
    let Some(program) = programs::file_of(PROGRAM) else {
        return Err(String::from("the system has no program that could show it"));
    };
    let mut arguments: Vec<&str> = Vec::with_capacity(buttons.len() + 3);
    if warning {
        arguments.push(WARNING);
    }
    arguments.push(title);
    arguments.push(text);
    arguments.extend(buttons.iter().take(MAX_BUTTONS));
    match process::spawn(&program, &arguments, false) {
        Ok(child) => Ok(Question {
            child,
            buttons: buttons.len().clamp(1, MAX_BUTTONS),
        }),
        Err(error) => Err(process::describe(error)),
    }
}

/// Shows something the user has to know, with an "OK" button.
pub fn tell(title: &str, text: &str, warning: bool) -> Result<Question, NotAsked> {
    ask(title, text, &[], warning)
}

impl Question {
    /// The number of the button that was chosen, counted from 0; `None`
    /// while the question is still on the screen. A question that went
    /// away without an answer (its program was ended) counts as answered
    /// with the last button.
    pub fn answer(&self) -> Option<usize> {
        let last = self.buttons - 1;
        match self.child.wait_timeout(0) {
            Ok(None) => None,
            Ok(Some(Exit::Exited(code))) => {
                let button = code.checked_sub(FIRST_CODE).and_then(|button| usize::try_from(button).ok());
                Some(button.filter(|&button| button < self.buttons).unwrap_or(last))
            }
            Ok(Some(_)) | Err(_) => Some(last),
        }
    }

    /// Takes the question off the screen: nobody waits for the answer any
    /// more.
    pub fn withdraw(&self) {
        let _ = self.child.kill();
    }
}
