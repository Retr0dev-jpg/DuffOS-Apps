//! Draws a page of a document on the computer DuffOS is built on:
//!
//! ```text
//! cargo run -p pdf --example draw <file.pdf> <page, from 1> <dots per inch> <picture.ppm>
//! ```

use std::error::Error;
use std::time::Instant;

use pdf::hayro_syntax::Pdf;

fn main() -> Result<(), Box<dyn Error>> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let [file, page, dots, picture] = &words[..] else {
        return Err("usage: draw <file.pdf> <page, from 1> <dots per inch> <picture.ppm>".into());
    };
    let begin = Instant::now();
    let pdf = Pdf::new(std::fs::read(file)?).map_err(|error| format!("{error:?}"))?;
    let page = pdf.pages().get(page.parse::<usize>()?.wrapping_sub(1)).ok_or("there is no such page")?;
    let sheet = pdf::draw(page, dots.parse::<f64>()? / 72.0, &pdf::Cache::new(), &|| false)?;
    println!("{} x {} in {:?}, {} not shown", sheet.width, sheet.height, begin.elapsed(), sheet.not_shown);

    let mut ppm = format!("P6\n{} {}\n255\n", sheet.width, sheet.height).into_bytes();
    ppm.extend(sheet.pixels.iter().flat_map(|pixel| pixel.to_be_bytes().into_iter().skip(1)));
    std::fs::write(picture, ppm)?;
    Ok(())
}
