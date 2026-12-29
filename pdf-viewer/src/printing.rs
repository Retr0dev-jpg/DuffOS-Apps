//! Prints pages of a document.
//!
//! A thread of its own opens the document once more, so that whoever prints can go on
//! reading. If the document ends that thread, nothing was printed, and nothing else has
//! happened.

use alloc::vec::Vec;

use duffos_sdk::Error;
use duffos_sdk::files::{FsError, path};
use duffos_sdk::gui::canvas::Canvas;
use duffos_sdk::gui::color;
use duffos_sdk::gui::window::Window;
use duffos_sdk::print::{self, Colours, Order, Page, Progress, Unfinished};
use duffos_sdk::thread::Builder;
use pdf::hayro_syntax::Pdf;
use pdf::{Cache, MOST_PIXELS, PageError, Part, Sheet, points, stretch};

use crate::desk::{File, STACK_BYTES, Source, draw_what_fits, kept_for_the_window, open};

/// Begins to print what was ordered of a document with so many pages.
pub fn start(window: &Window, source: Source, file: File, pages: u32, order: Order) -> Result<Progress, Error> {
    let progress = Progress::new(window, &order);
    let (theirs, last) = (progress.clone(), progress.clone());
    // A printer that reads PDF draws the pages better than anybody could draw them for it. It
    // has no password, though, and gets all pages or none.
    let goes_as_it_is = order.printer.pdf && order.pages == (1..=pages) && source.password.is_none();
    let work = move || {
        if goes_as_it_is {
            print::run_pdf(title(&source), &order, &theirs, file.as_ref());
        } else {
            print_all(&source, &file, &order, &theirs);
        }
    };
    let builder = Builder::new("printing").stack_bytes(STACK_BYTES);
    builder.spawn_alone(kept_for_the_window(), work, move || last.abandon())?;
    Ok(progress)
}

fn title(source: &Source) -> &str {
    path::file_name(&source.path).unwrap_or_default()
}

fn print_all(source: &Source, file: &File, order: &Order, progress: &Progress) {
    // It was open a moment ago, so what can be wrong now is the memory.
    let pdf = open(file, source.password.as_deref()).map_err(|_| Unfinished::Failed(FsError::NoMemory));
    let cache = Cache::new();
    print::run(title(source), order, progress, &mut |job, number| {
        let pdf = pdf.as_ref().map_err(|why| *why)?;
        let place = Place::of(pdf, number as usize - 1, job.paper());
        let sheet = draw_what_fits(pdf, &cache, (place.page, place.scale), &|| progress.is_over()).map_err(|error| {
            match error {
                PageError::Stopped => Unfinished::Cancelled,
                PageError::NoMemory | PageError::TooLarge => Unfinished::Failed(FsError::NoMemory),
            }
        })?;
        let colours = if is_grey(&sheet) { Colours::Grey } else { Colours::Rgb };
        let mut rows = Vec::new();
        job.page(colours, &mut |canvas, top| place.lay(&sheet, canvas, top, &mut rows))?;
        if sheet.not_shown > 0 {
            job.is_incomplete();
        }
        Ok(())
    });
}

/// Whether nothing on a page has a colour.
fn is_grey(sheet: &Sheet) -> bool {
    // Each pixel that is like the one before it is as grey as that one.
    sheet.pixels.chunk_by(|one, other| one == other).all(|same| {
        let (red, green, blue) = color::layout().decode(same[0]).rgb();
        red == green && green == blue
    })
}

/// Where a page of the document is on the paper: in the middle, as large as it can be drawn
/// and as there is room, and turned if it is wide and the paper is high. The margin is its
/// own.
struct Place {
    page: usize,
    /// How many dots a point gets.
    scale: f64,
    is_turned: bool,
    /// The size of the page in dots, as it is read, and where it begins on the paper.
    size: (i32, i32),
    corner: (i32, i32),
}

impl Place {
    fn of(pdf: &Pdf, page: usize, paper: &Page) -> Self {
        let (width, height) = points(&pdf.pages()[page]);
        let is_turned = (width > height) != (paper.width > paper.height) && width != height;
        let (across, down) = if is_turned { (paper.height, paper.width) } else { (paper.width, paper.height) };
        let most = f64::from(MOST_PIXELS);
        let scale = (f64::from(across) / width).min(f64::from(down) / height).min(most / width).min(most / height);
        // Exactly as many dots as the page is drawn with: stretched by one it would not be
        // sharp. In this scale it is not too large.
        let size = pdf::size(&pdf.pages()[page], scale).map_or((across, down), |(width, height)| (width as i32, height as i32));
        let (wide, high) = if is_turned { (size.1, size.0) } else { size };
        Self {
            page,
            scale,
            is_turned,
            size,
            corner: ((paper.width - wide) / 2, (paper.height - high) / 2),
        }
    }

    /// Lays the lines of the paper from `top` on into a canvas.
    fn lay(&self, sheet: &Sheet, canvas: &mut Canvas<'_>, top: i32, rows: &mut Vec<u32>) {
        let lines = canvas.bounds().h;
        // The part of the page that is on these lines, counted from where it begins.
        let from = (top - self.corner.1).max(0);
        let height = if self.is_turned { self.size.0 } else { self.size.1 };
        let to = (top + lines - self.corner.1).min(height);
        if from >= to {
            return;
        }
        let (x, y) = (self.corner.0, self.corner.1 + from - top);
        let width = sheet.width as usize;
        if !self.is_turned {
            let part = Part { whole: self.size, left: 0, top: from, width: self.size.0, height: to - from };
            stretch(&sheet.pixels, width, part, rows);
            canvas.draw_image(x, y, rows, self.size.0 as usize);
            return;
        }
        // Turned to the right: the lines of the paper are the columns of the page, and the
        // last line of the page is the first column of the paper.
        let part = Part { whole: self.size, left: from, top: 0, width: to - from, height: self.size.1 };
        stretch(&sheet.pixels, width, part, rows);
        let columns = (to - from) as usize;
        for (row, line) in rows.chunks_exact(columns).enumerate() {
            for (column, &pixel) in line.iter().enumerate() {
                canvas.put_pixel(x + self.size.1 - 1 - row as i32, y + column as i32, pixel);
            }
        }
    }
}
