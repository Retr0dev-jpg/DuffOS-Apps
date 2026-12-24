//! The covers. A photograph takes a moment to be read, so a thread of its own does it: the
//! music and the window go on.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_picture::{Size, decode};
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::resize::Source;
use duffos_sdk::gui::view::{self, View};
use duffos_sdk::gui::window::Poster;
use duffos_sdk::sync::{Mutex, Receiver, Sender, channel};
use duffos_sdk::{Error, thread};

use super::sound::Seen;

/// Side of a cover in the window.
pub const SIDE: u32 = 72;
/// A cover that takes more bytes than this is left out, and one with more pixels.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_SIZE: Size = Size { width: 4096, height: 4096 };
const STACK_BYTES: u64 = 256 * 1024;
/// How many are kept: that of the song that is heard, and that of the next one, which is
/// opened before this one is over.
const KEPT: usize = 2;

/// A cover as the file has it.
pub struct Wrapped {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// A cover as it is shown.
pub struct Cover {
    /// The song that it is of.
    pub path: String,
    /// Where in the square of [`SIDE`] it is, and its pixels, with what is behind it still
    /// to be laid under them.
    pub rect: Rect,
    pub pixels: Vec<u32>,
}

/// Starts the thread, and returns where the covers go. It leaves them in `seen`.
pub fn start(window: Poster, seen: Arc<Mutex<Seen>>) -> Result<Sender<Wrapped>, Error> {
    let (covers, to_do) = channel();
    thread::Builder::new("player: covers").stack_bytes(STACK_BYTES).spawn(move || run(window, &seen, &to_do))?;
    Ok(covers)
}

fn run(window: Poster, seen: &Mutex<Seen>, to_do: &Receiver<Wrapped>) {
    while let Some(mut wrapped) = to_do.recv() {
        // Whoever goes through his songs quickly wants to see that of the last one.
        while let Ok(newer) = to_do.recv_for(0) {
            wrapped = newer;
        }
        if let Some(cover) = unwrapped(wrapped) {
            let mut seen = seen.lock();
            // A song that is opened again, because it is played again, has the same one: that
            // of the other song would have to go for it.
            seen.covers.retain(|known| known.path != cover.path);
            seen.covers.insert(0, Arc::new(cover));
            seen.covers.truncate(KEPT);
            drop(seen);
            // The window finds it as well when it looks for another reason.
            let _ = window.post(0);
        }
    }
}

/// Reads a cover and makes it as large as it is shown. A damaged one is none.
fn unwrapped(wrapped: Wrapped) -> Option<Cover> {
    let mut picture = decode(&wrapped.bytes, MAX_SIZE).ok()?;
    view::multiply(&mut picture.pixels);
    let view = View::new((picture.width, picture.height), (SIDE, SIDE));
    let rect = view.visible();
    let mut pixels = alloc::vec![0; (rect.w * rect.h) as usize];
    view.draw(Source::new(&picture.pixels, picture.width), &mut pixels);
    Some(Cover { path: wrapped.path, rect, pixels })
}
