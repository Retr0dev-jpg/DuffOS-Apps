//! What leads from one place of a document to another: its outline, and the links on its
//! pages.
//!
//! All of it is lists of things that name each other, and in a document that is damaged
//! they may name each other in a ring. So everything that was looked at is looked at
//! once, and of everything there is a most.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::hayro_syntax::object::{self, Array, Dict, MaybeRef, Name, Object, ObjectIdentifier};
use hayro_interpret::kurbo::{Point, Rect};

use crate::Spot;
use crate::text::place_of;

/// An outline has at most so many headings, and a page so many links.
const MOST_HEADINGS: usize = 1 << 13;
const MOST_LINKS: usize = 1 << 12;
/// Names of places are looked for in at most so many lists.
const MOST_LISTS: usize = 1 << 12;
/// The title of a heading is no longer than this, in characters.
const MOST_LETTERS: usize = 200;

/// A place in a document.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Target {
    /// The page, counted from 0.
    pub page: usize,
    /// How far down on it, in points. `None` for the page as a whole.
    pub top: Option<f32>,
}

/// A line of the outline.
#[derive(Clone, PartialEq, Debug)]
pub struct Heading {
    pub title: String,
    /// How many others it is below.
    pub level: usize,
    pub target: Option<Target>,
}

/// Where a link leads to.
#[derive(Clone, PartialEq, Debug)]
pub enum Way {
    To(Target),
    /// To an address outside of the document.
    Out(String),
}

/// A link on a page.
#[derive(Clone, PartialEq, Debug)]
pub struct Link {
    pub spot: Spot,
    pub way: Way,
}

/// Finds places in a document.
pub struct Places<'a> {
    pdf: &'a Pdf,
    root: Option<Dict<'a>>,
    /// The number of each page, by what others call it.
    pages: BTreeMap<ObjectIdentifier, usize>,
}

impl<'a> Places<'a> {
    pub fn new(pdf: &'a Pdf) -> Self {
        let pages = pdf.pages().iter().enumerate().filter_map(|(number, page)| Some((page.raw().obj_id()?, number)));
        Self { pdf, root: pdf.xref().get(pdf.xref().root_id()), pages: pages.collect() }
    }

    /// The headings of the document, from the first to the last. Many have none.
    pub fn outline(&self) -> Vec<Heading> {
        let mut headings = Vec::new();
        let Some(outline) = self.root.as_ref().and_then(|root| root.get::<Dict<'_>>("Outlines")) else {
            return headings;
        };
        let mut seen = BTreeSet::new();
        let mut follow = |from: &Dict<'a>, key: &str| {
            let id: ObjectIdentifier = from.get_ref(key)?.into();
            if seen.insert(id) { self.pdf.xref().get::<Dict<'_>>(id) } else { None }
        };
        let mut waiting: Vec<(Dict<'_>, usize)> = follow(&outline, "First").map(|first| (first, 0)).into_iter().collect();
        while let Some((heading, level)) = waiting.pop()
            && headings.len() < MOST_HEADINGS
        {
            // What is below a heading comes before what is beside it.
            waiting.extend(follow(&heading, "Next").map(|next| (next, level)));
            waiting.extend(follow(&heading, "First").map(|first| (first, level + 1)));
            let title = heading.get::<object::String<'_>>("Title").map(|title| words(&title)).unwrap_or_default();
            if !title.is_empty() {
                headings.push(Heading { title, level, target: self.target_of(&heading) });
            }
        }
        headings
    }

    /// The links on a page, counted from 0.
    pub fn links(&self, page: usize) -> Vec<Link> {
        let Some(page) = self.pdf.pages().get(page) else { return Vec::new() };
        let Some(notes) = page.raw().get::<Array<'_>>("Annots") else { return Vec::new() };
        let place = place_of(page);
        let link = |note: Dict<'a>| {
            if note.get::<Name<'_>>("Subtype")?.as_str() != "Link" {
                return None;
            }
            let area = note.get::<object::Rect>("Rect")?;
            let spot = Spot::of(place.transform_rect_bbox(Rect::new(area.x0, area.y0, area.x1, area.y1)));
            let address = || note.get::<Dict<'_>>("A")?.get::<object::String<'_>>("URI").map(|address| words(&address));
            let way = self.target_of(&note).map(Way::To).or_else(|| address().map(Way::Out))?;
            Some(Link { spot, way })
        };
        notes.iter::<Dict<'_>>().take(MOST_LINKS).filter_map(link).collect()
    }

    /// Where a heading or a link leads to within the document.
    fn target_of(&self, from: &Dict<'a>) -> Option<Target> {
        let place = from.get::<Object<'_>>("Dest").or_else(|| {
            let action = from.get::<Dict<'_>>("A")?;
            if action.get::<Name<'_>>("S")?.as_str() == "GoTo" { action.get::<Object<'_>>("D") } else { None }
        })?;
        let place = match place {
            Object::Array(place) => place,
            // It has a name, and what that means is said somewhere else.
            Object::Name(name) => as_place(self.named(name.as_ref())?)?,
            Object::String(name) => as_place(self.named(name.as_bytes())?)?,
            _ => return None,
        };
        self.target_at(&place)
    }

    /// What a place says: the page, how it is to be shown, and with that how far down.
    fn target_at(&self, place: &Array<'a>) -> Option<Target> {
        let page = match place.raw_iter().next()? {
            MaybeRef::Ref(page) => *self.pages.get(&page.into())?,
            MaybeRef::NotRef(number) => usize::try_from(number.into_i32()?).ok()?,
        };
        let shown = self.pdf.pages().get(page)?;
        let mut rest = place.iter::<Object<'_>>().skip(1);
        let how = rest.next().and_then(Object::into_name);
        let numbers: Vec<Option<f32>> = rest.take(4).map(Object::into_f32).collect();
        let number = |at: usize| numbers.get(at).copied().flatten().map(f64::from);
        let point = match how.as_ref().map(Name::as_str) {
            Some("XYZ") => number(1).map(|top| (number(0).unwrap_or(0.0), top)),
            Some("FitH" | "FitBH") => number(0).map(|top| (0.0, top)),
            Some("FitR") => number(3).map(|top| (number(0).unwrap_or(0.0), top)),
            _ => None,
        };
        let top = point.map(|point| (place_of(shown) * Point::from(point)).y as f32).filter(|top| top.is_finite());
        Some(Target { page, top })
    }

    /// What a name of a place stands for.
    fn named(&self, name: &[u8]) -> Option<Object<'a>> {
        let root = self.root.as_ref()?;
        // Documents of long ago have one list for all.
        if let Some(found) = root.get::<Dict<'_>>("Dests").and_then(|all| all.get::<Object<'_>>(name)) {
            return Some(found);
        }
        // Later ones have a list of lists, each of which says from which name to which
        // it goes. All of them are looked through: some say it wrongly.
        let mut waiting = Vec::from([root.get::<Dict<'_>>("Names")?.get::<Dict<'_>>("Dests")?]);
        let mut seen = BTreeSet::new();
        while let Some(list) = waiting.pop() {
            if let Some(names) = list.get::<Array<'_>>("Names") {
                let mut entries = names.iter::<Object<'_>>();
                while let (Some(key), Some(value)) = (entries.next(), entries.next()) {
                    if key.into_string().is_some_and(|key| key.as_bytes() == name) {
                        return Some(value);
                    }
                }
            }
            for below in list.get::<Array<'_>>("Kids").iter().flat_map(Array::raw_iter) {
                let Some(below) = below.as_obj_ref().map(ObjectIdentifier::from) else { continue };
                if seen.len() < MOST_LISTS && seen.insert(below) {
                    waiting.extend(self.pdf.xref().get::<Dict<'_>>(below));
                }
            }
        }
        None
    }
}

/// What a name stands for is a place, or says one.
fn as_place(named: Object<'_>) -> Option<Array<'_>> {
    match named {
        Object::Array(place) => Some(place),
        Object::Dict(says) => says.get::<Array<'_>>("D"),
        _ => None,
    }
}

/// The letters from 0x80 to 0xA0 in the code that PDF has of its own. The others are where
/// Latin-1 has them.
const LETTERS: [char; 33] = [
    '•', '†', '‡', '…', '—', '–', 'ƒ', '⁄', '‹', '›', '−', '‰', '„', '“', '”', '‘', '’', '‚', '™', 'ﬁ', 'ﬂ', 'Ł', 'Œ', 'Š',
    'Ÿ', 'Ž', 'ı', 'ł', 'œ', 'š', 'ž', ' ', '€',
];

/// A text for people: in UTF-16 or UTF-8 if it begins as such a text does. What would not
/// be seen is left out, and it is one line.
fn words(text: &[u8]) -> String {
    let wide = |text: &[u8], read: fn([u8; 2]) -> u16| {
        let units = text.as_chunks().0.iter().map(|pair| read(*pair));
        char::decode_utf16(units).map(|letter| letter.unwrap_or('\u{FFFD}')).collect::<String>()
    };
    let letters = match text {
        [0xFE, 0xFF, rest @ ..] => wide(rest, u16::from_be_bytes),
        [0xFF, 0xFE, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => text
            .iter()
            .map(|&byte| match byte {
                0x80..=0xA0 => LETTERS[usize::from(byte - 0x80)],
                _ => char::from(byte),
            })
            .collect(),
    };
    let mut words = String::new();
    for letter in letters.chars().map(|letter| if letter.is_whitespace() { ' ' } else { letter }).take(MOST_LETTERS) {
        if !letter.is_control() && !(letter == ' ' && (words.is_empty() || words.ends_with(' '))) {
            words.push(letter);
        }
    }
    words.truncate(words.trim_end().len());
    words
}

#[cfg(test)]
mod tests {
    use super::words;

    #[test]
    fn words_are_read_in_three_codes() {
        assert_eq!(words(b"Chapter 1"), "Chapter 1");
        assert_eq!(words(b"Citt\xE0 \x84 5 \xA0"), "Città — 5 €");
        assert_eq!(words(b"\xFE\xFF\x00C\x00i\x00t\x00t\x00\xE0"), "Città");
        assert_eq!(words(b"\xFF\xFEC\x00\xE0\x00"), "Cà");
        assert_eq!(words(b"\xEF\xBB\xBFCitt\xC3\xA0"), "Città");
        assert_eq!(words(b"  two\r\n lines\x00 "), "two lines");
        assert_eq!(words(b"\xFE\xFF"), "");
    }
}
