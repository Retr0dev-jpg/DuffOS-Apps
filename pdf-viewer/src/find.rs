//! Finding words in the document.

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::widgets::TextField;
use duffos_sdk::lang::tr;
use pdf::{GAP, Spot, Target};

use super::document::Letter;
use super::{FIND_HINT, Focus, Viewer};

/// What is marked is looked for if it is not longer than this, in bytes.
const MOST_MARKED: usize = 60;

/// The words that are looked for, and where they are.
pub struct Find {
    pub field: TextField,
    pub number: u32,
    /// What is looked for now; nothing as long as nothing was typed.
    pub needle: Option<Arc<[char]>>,
    /// The page that was in view when it was begun.
    pub from: usize,
    /// How many pages from there on the thread before has looked through, if it has ended.
    pub done: usize,
    /// Every place, with its end, and where that is on the page.
    pub hits: BTreeMap<Letter, (usize, Vec<Spot>)>,
    pub current: Option<Letter>,
    pub is_over: bool,
    /// Something was typed then, and is not looked for yet.
    pub typed: Option<u64>,
}

impl Find {
    /// Which of the places is shown, counted from 1.
    pub fn place(&self) -> usize {
        self.current.map_or(0, |current| self.hits.range(..=current).count())
    }

    /// The next place, or the one before. Behind the last one comes the first.
    pub fn step(&mut self, forward: bool) {
        let current = self.current.unwrap_or_default();
        let next = if forward {
            self.hits.range((current.0, current.1 + 1)..).next().or(self.hits.first_key_value())
        } else {
            self.hits.range(..current).next_back().or(self.hits.last_key_value())
        };
        self.current = next.map(|(place, _)| *place);
    }
}

impl Viewer {
    pub fn show_find(&mut self) {
        let marked = self.document.as_ref().map(|document| document.marked_text(MOST_MARKED)).unwrap_or_default();
        let find = self.find.get_or_insert_with(|| Find {
            field: TextField::new(tr(FIND_HINT)).with_icon(Icon::Search),
            number: 0,
            needle: None,
            from: 0,
            done: 0,
            hits: BTreeMap::new(),
            current: None,
            is_over: true,
            typed: None,
        });
        // One word, or a few, are what is looked for.
        if !marked.is_empty() && marked.len() <= MOST_MARKED && !marked.contains('\n') {
            find.field.set_text(&marked);
            find.typed = Some(0);
        }
        find.field.select_all();
        self.set_focus(Focus::Find);
        self.arrange();
    }

    pub fn hide_find(&mut self) {
        self.find = None;
        self.set_focus(Focus::Pages);
        self.arrange();
    }

    /// Looks for what is in the field, from the page on that is in view.
    pub fn search(&mut self) {
        let from = self.document.as_ref().map_or(0, |document| document.current(self.areas.room));
        let Some(find) = &mut self.find else { return };
        let needle = pdf::needle(&find.field.text());
        find.typed = None;
        if find.needle.as_deref().unwrap_or_default() == needle {
            return;
        }
        self.searches += 1;
        find.number = self.searches;
        find.needle = (!needle.is_empty()).then(|| needle.into());
        find.is_over = find.needle.is_none();
        (find.hits, find.current) = (BTreeMap::new(), None);
        (find.from, find.done) = (from, 0);
        self.stale = true;
        self.order();
    }

    /// Goes to the next place of the word, or to the one before.
    pub fn find_step(&mut self, forward: bool) {
        match &mut self.find {
            None => self.show_find(),
            Some(find) if find.typed.is_some() => self.search(),
            Some(find) => {
                find.step(forward);
                self.show_hit();
            }
        }
    }

    /// Scrolls to where the word is, if it is not in view.
    pub fn show_hit(&mut self) {
        let room = self.areas.room;
        let (Some(find), Some(document)) = (&self.find, &mut self.document) else { return };
        let Some(current) = find.current else { return };
        let Some(spot) = find.hits.get(&current).and_then(|(_, spots)| spots.first()) else { return };
        let target = Target { page: current.0, top: Some(spot.top) };
        let rect = document.spot_rect(current.0, spot, room);
        if rect.y < room.y + GAP || rect.bottom() > room.bottom() - GAP {
            document.go(target, room);
            // With some of what is above it.
            document.top -= i64::from(room.h / 3);
        }
        let rect = document.spot_rect(current.0, spot, room);
        if rect.x < room.x || rect.right() > room.right() {
            document.left += rect.x - room.x - room.w / 3;
        }
        self.scrolled();
    }
}
