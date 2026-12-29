//! Telling the user something: more than a program may, and in ways that it may
//! not. The system is expected to show the first five and to refuse the rest.

use alloc::format;
use alloc::string::String;

use duffos_sdk::abi::notify::MAX_BYTES;
use duffos_sdk::abi::{Error, call};
use duffos_sdk::notify::{self, Kind, Notification};
use duffos_sdk::{println, sys, time};

use crate::{KERNEL_HIGH, refused};

/// So many a program may tell within ten seconds.
const AT_ONCE: usize = 5;
/// Long enough for the desktop to show one before the next is told.
const PAUSE_MS: u64 = 300;

/// What each of them says: something short, something that needs attention, a
/// text that is longer than what is shown of it, one with characters in it that
/// are none, and something that is wrong.
fn notification(place: usize) -> (String, String, Kind) {
    match place {
        0 => (String::from("The first of five"), String::from("It has one line of text."), Kind::Info),
        1 => (String::from("The second of five"), String::from("Something needs attention."), Kind::Warning),
        2 => {
            let words = "This text goes on and on, and nobody has asked for all of it. ";
            (String::from("The third of five"), words.repeat(8), Kind::Info)
        }
        3 => (
            String::from("The \u{7}fourth\tof \u{1b}five"),
            String::from("A bell, a tab\r\nand a line\u{0} of its own."),
            Kind::Info,
        ),
        _ => (
            String::from("The fifth of five, with a title that is longer than a line has room for"),
            String::from("Something is wrong. This stays until it is answered."),
            Kind::Problem,
        ),
    }
}

/// Asks for what is refused in any case. None of these counts as told.
fn wrong_questions() -> bool {
    let kernel = KERNEL_HIGH as u64;
    let (text, text_len) = sys::span(b"Title\nText");
    let (no_title, no_title_len) = sys::span(b"\nno title");
    let (no_text, no_text_len) = sys::span(&[0xFF, 0xFE, 0xFD]);
    let long = "x".repeat(MAX_BYTES + 1);
    let (long, long_len) = sys::span(long.as_bytes());
    let mut all = true;
    let mut ask = |what: &str, arguments: [u64; 6], expected: Error| {
        all &= refused(what, call::NOTIFY, arguments, expected);
    };
    ask("a notification from memory of the kernel", [kernel, 16, 0, 0, 0, 0], Error::BadAddress);
    ask("one of no kind there is", [text, text_len, 3, 0, 0, 0], Error::BadArgument);
    ask("one without a title", [no_title, no_title_len, 0, 0, 0, 0], Error::BadArgument);
    ask("one without anything", [text, 0, 0, 0, 0, 0], Error::BadArgument);
    ask("one of bytes that are no text", [no_text, no_text_len, 0, 0, 0, 0], Error::BadText);
    ask("one that is too long", [long, long_len, 0, 0, 0, 0], Error::BadArgument);
    ask("one with an argument that is too long", [text, text_len, 0, long, long_len, 0], Error::BadArgument);
    ask("one with something behind the last argument", [text, text_len, 0, 0, 0, 1], Error::BadArgument);
    all &= refused("taking back one that nobody has made", call::NOTIFY_WITHDRAW, [u64::MAX, 0, 0, 0, 0, 0], Error::NotFound);
    // The screen is not a program's either.
    all &= refused("another size for the screen", call::SCREEN_SET, [0, 640, 480, 0, 0, 0], Error::NotAllowed);
    all
}

pub fn tell_too_much() -> i32 {
    let mut all = wrong_questions();
    let mut first = 0;
    for place in 0..=AT_ONCE {
        let (title, text, kind) = notification(place);
        let told = notify::show(&Notification { title: &title, text: &text, kind, argument: Some("again") });
        match told {
            Ok(number) => {
                println!("faults: notification {} of {AT_ONCE}: told, with the number {number}", place + 1);
                // The one before the first is somebody else's, if there is one.
                if place == 0 {
                    first = number;
                }
                if place == 0 && number > 1 {
                    let question = format!("taking back number {}, which is not mine", number - 1);
                    all &= refused(&question, call::NOTIFY_WITHDRAW, [u64::from(number) - 1, 0, 0, 0, 0, 0], Error::NotFound);
                }
                let _ = time::sleep_ms(PAUSE_MS);
            }
            Err(error) => {
                println!("faults: notification {}: refused ({})", place + 1, error.message());
                // Refused from the first on, if the program was started a moment
                // ago already: being started again gives it no more.
                all &= error == Error::Busy && (place == AT_ONCE || place == 0);
                break;
            }
        }
        all &= place < AT_ONCE;
    }
    // Its own it can take back, and once.
    if first > 0 {
        let again = (notify::withdraw(first), notify::withdraw(first));
        println!("faults: took number {first} back{}", if again == (Ok(()), Err(Error::NotFound)) { "" } else { ": NOT AS EXPECTED" });
        all &= again == (Ok(()), Err(Error::NotFound));
    }
    println!("faults: {}", if all { "what was too much was refused, and nothing else." } else { "NOT EVERYTHING CAME OUT AS EXPECTED." });
    if all { 0 } else { 3 }
}
