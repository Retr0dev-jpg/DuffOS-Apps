//! Keeping a picture: it goes into the folder for pictures of the user, as a PNG file, which has every
//! point as the camera sent it.
//!
//! Packing it takes a moment, on a slow computer a second or two. A thread of its own does it,
//! and the live picture goes on.

use alloc::format;
use alloc::string::{String, ToString};

use duffos_picture::{Picture, to_png};
use duffos_sdk::files::{self as fs, FsError, WriteMode, path};
use duffos_sdk::gui::window::Poster;
use duffos_sdk::lang::tr_name;
use duffos_sdk::thread::{self, JoinHandle};
use duffos_sdk::{Error, time};

/// Where the pictures go.
pub const FOLDER: &str = "/Home/Pictures";
const STACK_BYTES: u64 = 256 * 1024;

/// Starts the thread. It tells `window` when it is done, and says the path of the file.
pub fn keep(picture: Picture, window: Poster) -> Result<JoinHandle<Result<String, FsError>>, Error> {
    thread::Builder::new("camera: keeping").stack_bytes(STACK_BYTES).spawn(move || {
        let done = write(&picture);
        let _ = window.post(0);
        done
    })
}

/// The name of a picture that is taken now. Without a clock there is no time in it.
fn name() -> String {
    let who = tr_name("Camera");
    match time::now() {
        Some(now) => format!(
            "{who} {:04}-{:02}-{:02} {:02}.{:02}.{:02}",
            now.year, now.month, now.day, now.hour, now.minute, now.second
        ),
        None => who.to_string(),
    }
}

fn write(picture: &Picture) -> Result<String, FsError> {
    let name = name();
    // Nobody calls it off, and the picture is one: only the memory can be too small.
    let file = to_png(picture, &mut || true).map_err(|_| FsError::NoMemory)?;
    fs::create_dirs(FOLDER)?;
    // Whoever is quick takes two in one second.
    let mut path = path::join(FOLDER, &format!("{name}.png"));
    let mut number = 2;
    while fs::metadata(&path).is_ok() {
        path = path::join(FOLDER, &format!("{name} ({number}).png"));
        number += 1;
    }
    if let Err(error) = fs::write(&path, &file, WriteMode::Replace).and_then(|()| fs::sync(&path)) {
        // Half a picture is of no use.
        let _ = fs::remove(&path);
        return Err(error);
    }
    Ok(path)
}
