//! Prints the picture that is seen, on a page of its own.
//!
//! A thread of its own does that, so that the window answers meanwhile. It reads the
//! pixels where they are: a picture is in memory once, however large it is and whoever
//! looks at it.

use alloc::string::String;
use alloc::sync::Arc;

use duffos_picture::Picture;
use duffos_sdk::gui::resize::Source;
use duffos_sdk::gui::window::Window;
use duffos_sdk::print::{self, Colours, Order, Place, Progress};
use duffos_sdk::thread::Builder;
use duffos_sdk::{Error, test_line};

use super::keep_free;

/// What it takes to make a page: one band of it as it is drawn, twice while a picture is
/// turned, once more as dots, and what of it is not on the disk yet.
const PAGE_BYTES: usize = 16 * 1024 * 1024;
/// So many pixels are looked at before it is asked whether anybody still wants the page.
const PIXELS_AT_ONCE: usize = 1024 * 1024;

/// Begins to print a picture, which is seen turned to the right by so many quarters.
/// So many bytes are left for the window meanwhile. Nothing is begun if there is not
/// enough memory for all of it.
pub fn start(window: &Window, title: String, picture: Arc<Picture>, turns: u8, order: Order, leaves: usize) -> Result<Progress, Error> {
    // A thread that finds no memory in the middle of it would never give the picture back.
    keep_free(leaves + PAGE_BYTES).ok_or(Error::NoMemory)?;
    let progress = Progress::new(window, &order);
    let (theirs, last) = (progress.clone(), progress.clone());
    let work = move || {
        print::run(&title, &order, &theirs, &mut |job, _| {
            let place = Place::new((picture.width, picture.height), turns, job.paper());
            let colours = if is_grey(&picture.pixels, &theirs) { Colours::Grey } else { Colours::Rgb };
            let (area, turned) = (place.area(), 90 * u32::from(place.turns()));
            test_line!("pictures", "{title} on paper: {} x {} dots from {},{} on, turned by {turned}, {colours:?}", area.w, area.h, area.x, area.y);
            let source = Source::new(&picture.pixels, picture.width);
            job.page(colours, &mut |canvas, top| {
                if !theirs.is_over() {
                    place.draw(source, canvas, top);
                }
            })
        });
    };
    Builder::new("printing").spawn_alone(leaves, work, move || last.abandon())?;
    Ok(progress)
}

/// Whether no pixel of a picture has a colour.
fn is_grey(pixels: &[u32], progress: &Progress) -> bool {
    pixels.chunks(PIXELS_AT_ONCE).all(|some| {
        !progress.is_over()
            && some.iter().all(|pixel| {
                let [_, red, green, blue] = pixel.to_be_bytes();
                red == green && green == blue
            })
    })
}
