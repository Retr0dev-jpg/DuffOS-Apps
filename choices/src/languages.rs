//! The languages the system has texts in.
//!
//! English is in the programs themselves; every other language is a folder of
//! `/System/Languages`, and calls itself what its file `language.txt` says.

use alloc::vec;
use alloc::vec::Vec;

use duffos_sdk::fs;
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font;
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::lang::{ENGLISH, Locale, files as texts};
use duffos_sdk::registry::system::Language;

/// A language there are texts in.
pub struct Offered {
    pub language: Language,
    pub locale: Locale,
}

impl Offered {
    /// What the language calls itself. A file that lacks the name has the
    /// English one, and there the tag says more.
    pub fn name(&self) -> &str {
        let nameless = self.language != Language::ENGLISH && self.locale.name() == ENGLISH.name();
        if nameless { self.language.tag() } else { self.locale.name() }
    }

    /// Paints the language into a row of a list: its name, and the tag at the right.
    pub fn paint(&self, painter: &mut Painter<'_, '_>, area: Rect, is_chosen: bool) {
        let tag_x = area.right() - font::text_width(self.language.tag());
        let weight = if is_chosen { font::Weight::Bold } else { font::Weight::Regular };
        painter.text_fitted(area.x, text_y(area), self.name(), tag_x - 12 - area.x, theme::TEXT, weight);
        painter.text(tag_x, text_y(area), self.language.tag(), theme::TEXT_MUTED);
    }
}

/// The languages there are texts in: English, and the folders that have a file
/// with the name of a language in them, in the order of these names.
pub fn all() -> Vec<Offered> {
    let entries = fs::list_readable(texts::FOLDER).map(|listing| listing.entries).unwrap_or_default();
    let mut others: Vec<Offered> = entries
        .iter()
        .filter(|entry| entry.is_folder)
        .filter_map(|entry| {
            let language = Language::parse(&entry.name).filter(|language| *language != Language::ENGLISH)?;
            let text = fs::read_to_string(&texts::path(language.tag(), texts::LANGUAGE)).ok()?;
            let (locale, _) = Locale::parse(&text);
            Some(Offered { language, locale })
        })
        .collect();
    others.sort_by(|one, other| one.name().cmp(other.name()));
    let english = Offered {
        language: Language::ENGLISH,
        locale: ENGLISH.clone(),
    };
    let mut offered = vec![english];
    offered.extend(others);
    offered
}
