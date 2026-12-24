//! The text of a page: which letters it has, and where they are.
//!
//! A page knows nothing of words or lines. It says "this letter here, that one there", in
//! the order the program that wrote it liked best, which is that of reading in nearly
//! every document. From the places of the letters follows where a word ends and where a
//! line does.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;
use core::ops::Range;

use hayro_interpret::font::{Glyph, GlyphRun};
use hayro_interpret::hayro_cmap::BfString;
use hayro_interpret::hayro_syntax::page::Page;
use hayro_interpret::kurbo::{Affine, BezPath, Point, Rect, Vec2};
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterSettings, SoftMask,
    TransformExt, interpret_page,
};

use crate::{Cache, PageError, points};

/// Of a page with more characters than this the rest is left out: a book has two or three
/// thousand on one.
const MOST_LETTERS: usize = 1 << 18;
/// And after so many steps nobody goes on looking for more text. A page can have steps
/// without an end; a plan with a hundred thousand lines has some hundred thousand.
const MOST_STEPS: u32 = 1 << 22;

/// Letters are measured in units of which so many are the height of a line.
const EM: f64 = 1000.0;
/// What a letter takes above the line it stands on, and below it, in these units.
const ABOVE: f64 = 780.0;
const BELOW: f64 = 220.0;
/// Of a letter that does not say how wide it is.
const USUAL_WIDTH: f64 = 500.0;
/// A gap that is wider than this part of the height is one between two words.
const WORD_GAP: f64 = 0.18;
/// A letter that is farther above or below the one before it than this part of the height
/// stands in another line; or one that is so far back.
const LINE_STEP: f64 = 0.55;

/// What stands for a letter nobody knows the meaning of.
const UNKNOWN: char = '\u{FFFD}';

/// A place on a page: left, top, right and bottom, in points from the upper left corner of
/// the page as it is seen.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Spot {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Spot {
    pub(crate) fn of(area: Rect) -> Self {
        Self { left: area.x0 as f32, top: area.y0 as f32, right: area.x1 as f32, bottom: area.y1 as f32 }
    }

    fn with(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        (self.left..=self.right).contains(&x) && (self.top..=self.bottom).contains(&y)
    }

    /// How far away a point is: across, and up or down.
    fn distance(&self, x: f32, y: f32) -> (f32, f32) {
        ((self.left - x).max(x - self.right).max(0.0), (self.top - y).max(y - self.bottom).max(0.0))
    }
}

/// The text of a page. What stands in it is named by its number, counted from 0.
#[derive(Default)]
pub struct Text {
    /// The characters. A blank is there where a gap is, and `'\n'` at the end of a line.
    letters: Vec<char>,
    /// Where each of them is.
    spots: Vec<Spot>,
}

/// Reads the text of a page. `stop` is asked again and again whether to give up, as in
/// [`crate::draw`].
pub fn text<'a>(page: &Page<'a>, cache: &Cache<'a>, stop: &dyn Fn() -> bool) -> Result<Text, PageError> {
    let (width, height) = points(page);
    let mut reader = Reader { text: Text::default(), before: None, run: None, size: (width, height), steps: Cell::new(0), stop };
    let whole = Rect::new(0.0, 0.0, width, height);
    let settings = InterpreterSettings::default();
    let mut context = Context::new(place_of(page), whole, &cache.interpreter, page.xref(), settings);
    interpret_page(page, &mut context, &mut reader);
    if stop() { Err(PageError::Stopped) } else { Ok(reader.text) }
}

/// From the numbers in a page to points from its upper left corner.
pub(crate) fn place_of(page: &Page<'_>) -> Affine {
    let ((width, height), (across, down)) = (points(page), page.render_dimensions());
    Affine::scale_non_uniform(width / f64::from(across), height / f64::from(down)) * page.initial_transform(true).to_kurbo()
}

/// Takes the letters out of what is drawn on a page.
struct Reader<'s> {
    text: Text,
    /// Where the letter before ended, and in which direction it was written: a vector as
    /// long as a line is high.
    before: Option<(Point, Vec2)>,
    /// Where the piece of text before began, and which letters it had.
    run: Option<(Point, Range<usize>)>,
    size: (f64, f64),
    /// How many steps there were on the page.
    steps: Cell<u32>,
    stop: &'s dyn Fn() -> bool,
}

impl Reader<'_> {
    fn push(&mut self, letter: char, spot: Spot) {
        self.text.letters.push(letter);
        self.text.spots.push(spot);
    }

    /// Whether the last character is a blank or the end of a line, or there is none.
    fn after_blank(&self) -> bool {
        self.text.letters.last().is_none_or(|letter| letter.is_whitespace())
    }

    /// A letter that is `width` units wide. `place` leads from its units to the page.
    fn letter(&mut self, meaning: Option<BfString>, width: f64, place: Affine) {
        let start = place * Point::ZERO;
        let end = place * Point::new(width, 0.0);
        let along = place * Point::new(EM, 0.0) - start;
        let up = place * Point::new(0.0, EM) - start;
        let height = up.hypot();
        if !(start.is_finite() && end.is_finite() && height.is_finite() && height > 0.0) {
            return;
        }
        let corners = [(0.0, -BELOW), (width, -BELOW), (width, ABOVE), (0.0, ABOVE)].map(|corner| place * Point::from(corner));
        let area = corners[1..].iter().fold(Rect::from_points(corners[0], corners[0]), |area, corner| area.union_pt(*corner));
        // What nobody can see does not belong to the page.
        let middle = area.center();
        if !(0.0..=self.size.0).contains(&middle.x) || !(0.0..=self.size.1).contains(&middle.y) {
            return;
        }

        // Along the line, and across it.
        let direction = if along.hypot() > 0.0 { along / along.hypot() } else { Vec2::new(1.0, 0.0) };
        if let Some((last, last_direction)) = self.before {
            let step = start - last;
            let (ahead, aside) = (step.dot(direction), step.cross(direction).abs());
            let turned = last_direction.dot(direction) < 0.9;
            if turned || aside > LINE_STEP * height || ahead < -LINE_STEP * height {
                let at = self.text.spots.last().copied().unwrap_or_default();
                match self.text.letters.last_mut() {
                    // Nobody sees a blank there.
                    Some(blank @ (' ' | '\n')) => *blank = '\n',
                    Some(_) => self.push('\n', Spot { left: at.right, ..at }),
                    None => {}
                }
            } else if ahead > WORD_GAP * height && !self.after_blank() {
                self.push(' ', Spot::of(Rect::from_points(last, Point::new(start.x, start.y - ABOVE / EM * height))));
            }
        }
        self.before = Some((end, direction));

        let mut one = [UNKNOWN];
        let several: Vec<char>;
        let letters: &[char] = match &meaning {
            Some(BfString::Char(letter)) => {
                one[0] = *letter;
                &one
            }
            Some(BfString::String(letters)) => {
                several = letters.chars().collect();
                &several
            }
            None => &one,
        };
        // Two letters that are one on paper, like "fi", share its place.
        for (number, &letter) in letters.iter().enumerate() {
            let part = |part: f64| area.x0 + area.width() * (number as f64 + part) / letters.len() as f64;
            if let Some(joined) = joined(letter) {
                let count = joined.len() as f64;
                for (at, letter) in joined.chars().enumerate() {
                    self.push(letter, Spot::of(Rect { x0: part(at as f64 / count), x1: part((at + 1) as f64 / count), ..area }));
                }
                continue;
            }
            let letter = match letter {
                // What says where a word may be cut is not seen.
                '\u{AD}' => continue,
                letter if letter.is_whitespace() || letter.is_control() => ' ',
                letter => letter,
            };
            if letter == ' ' && self.after_blank() {
                continue;
            }
            self.push(letter, Spot::of(Rect { x0: part(0.0), x1: part(1.0), ..area }));
        }
    }
}

impl<'a> Device<'a> for Reader<'_> {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        let Some(first) = run.glyphs().first() else { return };
        let begun = props.transform * first.transform() * Point::ZERO;
        let (from, last, before) = (self.text.letters.len(), self.text.letters.last().copied(), self.before);
        for glyph in run.glyphs() {
            // A single piece of text can have more letters than a page may.
            if self.text.letters.len() >= MOST_LETTERS {
                break;
            }
            let (width, meaning) = match &**glyph {
                Glyph::Outline(outline) => (outline.advance_width(), outline.as_unicode()),
                Glyph::Type3(drawn) => (drawn.advance_width(), drawn.as_unicode()),
            };
            let width = width.map_or(USUAL_WIDTH, f64::from).clamp(0.0, 4.0 * EM);
            self.letter(meaning, width, props.transform * glyph.transform());
        }
        // The blank or the end of a line in front was put there and is not of the run.
        let is_seen = |letter: &char| !letter.is_whitespace();
        let ours = &self.text.letters[from..];
        let Some(first) = ours.iter().position(is_seen) else { return };
        let end = from + ours.iter().rposition(is_seen).map_or(0, |last| last + 1);
        let from_seen = from + first;
        // Letters are made bold by drawing them twice, a little aside; and those that are
        // filled and have a line around them come twice as well. They are read once.
        let spot = self.text.spots[from_seen];
        if let Some((place, same)) = &self.run
            && self.text.letters[same.clone()] == self.text.letters[from_seen..end]
            && (begun - *place).hypot() < 0.1 * f64::from(spot.bottom - spot.top)
        {
            self.text.letters.truncate(from);
            self.text.spots.truncate(from);
            if let (Some(letter), Some(last)) = (self.text.letters.last_mut(), last) {
                *letter = last;
            }
            self.before = before;
            return;
        }
        self.run = Some((begun, from_seen..end));
    }

    fn is_over(&self) -> bool {
        self.steps.set(self.steps.get().saturating_add(1));
        self.text.letters.len() >= MOST_LETTERS || self.steps.get() > MOST_STEPS || (self.stop)()
    }

    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// The letters of a sign that is several of them. Many fonts have one for "fi", and nobody
/// looks for that, or wants it in what was copied.
fn joined(letter: char) -> Option<&'static str> {
    Some(match letter {
        '\u{FB00}' => "ff",
        '\u{FB01}' => "fi",
        '\u{FB02}' => "fl",
        '\u{FB03}' => "ffi",
        '\u{FB04}' => "ffl",
        '\u{FB05}' | '\u{FB06}' => "st",
        _ => return None,
    })
}

/// A letter as it is compared: capitals are the same as small letters.
fn plain(letter: char) -> char {
    match letter {
        '\n' => ' ',
        '\u{2018}' | '\u{2019}' => '\'',
        '\u{201C}' | '\u{201D}' => '"',
        // Those of a few letters become two. It is enough that the first one is right.
        _ => letter.to_lowercase().next().unwrap_or(letter),
    }
}

impl Text {
    /// How many characters there are.
    pub fn count(&self) -> usize {
        self.letters.len()
    }

    pub fn is_empty(&self) -> bool {
        self.letters.is_empty()
    }

    /// The places where a word or a few are, `most` of them. They may go on in the next line,
    /// also if the last word of a line is divided. `needle` is what [`needle`] makes of what
    /// is looked for.
    pub fn find(&self, needle: &[char], most: usize) -> Vec<Range<usize>> {
        let mut found = Vec::new();
        let Some(&first) = needle.first() else { return found };
        let mut at = 0;
        while at < self.letters.len() && found.len() < most {
            if plain(self.letters[at]) == first
                && let Some(end) = self.goes_on(at, needle)
            {
                found.push(at..end);
                at = end;
            } else {
                at += 1;
            }
        }
        found
    }

    /// Where the needle ends if it begins at a place.
    fn goes_on(&self, at: usize, needle: &[char]) -> Option<usize> {
        let mut at = at;
        for (number, &wanted) in needle.iter().enumerate() {
            if wanted != '-' && self.letters[at..].starts_with(&['-', '\n']) {
                at += 2;
            }
            if plain(*self.letters.get(at)?) != wanted {
                return None;
            }
            at += 1;
            // A hyphen that belongs to the word can be the end of a line as well.
            let goes_on = needle.get(number + 1).is_some_and(|next| *next != ' ');
            if wanted == '-' && goes_on && self.letters.get(at) == Some(&'\n') {
                at += 1;
            }
        }
        Some(at)
    }

    /// The characters of a range as they can be put somewhere else.
    pub fn copy(&self, range: Range<usize>) -> String {
        let range = range.start.min(self.letters.len())..range.end.min(self.letters.len());
        self.letters.get(range).unwrap_or_default().iter().collect()
    }

    /// Where the characters of a range are: a place for each line.
    pub fn spots(&self, range: Range<usize>) -> Vec<Spot> {
        let mut spots: Vec<Spot> = Vec::new();
        let mut goes_on = false;
        for at in range.start..range.end.min(self.letters.len()) {
            if self.letters[at] == '\n' {
                goes_on = false;
                continue;
            }
            match spots.last_mut().filter(|_| goes_on) {
                Some(last) => *last = last.with(self.spots[at]),
                None => spots.push(self.spots[at]),
            }
            goes_on = true;
        }
        spots
    }

    /// Whether there is text at a point.
    pub fn is_at(&self, x: f32, y: f32) -> bool {
        self.spots.iter().any(|spot| spot.contains(x, y))
    }

    /// Between which characters a point is: the number of the one behind it. That is where
    /// marking begins and ends.
    pub fn nearest(&self, x: f32, y: f32) -> usize {
        // How far it is up or down matters more: whoever is beside a line means that line.
        let far = |spot: &Spot| {
            let (across, down) = spot.distance(x, y);
            across + 4.0 * down
        };
        let nearest = (0..self.letters.len())
            .filter(|&at| self.letters[at] != '\n')
            .min_by(|&one, &other| far(&self.spots[one]).total_cmp(&far(&self.spots[other])));
        nearest.map_or(0, |at| at + usize::from(x > (self.spots[at].left + self.spots[at].right) / 2.0))
    }

    /// The word at a place that [`Text::nearest`] has named.
    pub fn word(&self, at: usize) -> Range<usize> {
        let is_word = |at: &usize| self.letters.get(*at).is_some_and(|letter| letter.is_alphanumeric());
        let at = at.min(self.letters.len());
        let start = (0..at).rev().take_while(is_word).last().unwrap_or(at);
        let end = (at..self.letters.len()).take_while(is_word).last().map_or(at, |last| last + 1);
        start..end
    }

    /// The line at such a place.
    pub fn line(&self, at: usize) -> Range<usize> {
        let at = at.min(self.letters.len());
        let start = self.letters[..at].iter().rposition(|&letter| letter == '\n').map_or(0, |end| end + 1);
        let end = self.letters[at..].iter().position(|&letter| letter == '\n').map_or(self.letters.len(), |end| at + end);
        start..end
    }
}

/// What is looked for, as [`Text::find`] wants it.
pub fn needle(words: &str) -> Vec<char> {
    let mut needle: Vec<char> = Vec::new();
    for letter in words.trim().chars() {
        if let Some(joined) = joined(letter) {
            needle.extend(joined.chars());
        } else if !(letter.is_whitespace() && needle.last() == Some(&' ')) {
            needle.push(if letter.is_whitespace() { ' ' } else { plain(letter) });
        }
    }
    needle
}
