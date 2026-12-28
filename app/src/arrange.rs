//! One's own order: where it can be made, moving files in it, and saving it.
use crate::app::{Bridge, View};
use bridgecraft_core::library::Place;
use std::collections::HashMap;
use std::path::PathBuf;

impl Bridge {
    /// Where the files can be put in one's own order. That belongs to one folder or collection.
    pub fn can_arrange(&self) -> bool { self.can_drag() && !self.open.inside && !self.at_catalog() && !self.open.from_catalog && !self.files.is_best_first() }

    /// Not on the map or the timeline, which have an order of their own.
    pub fn can_drag(&self) -> bool { !self.review && !self.at_computer() && self.open.opening.is_none() && !matches!(self.look.view, View::Map | View::Timeline) }

    pub fn move_in_order(&mut self, to: usize) {
        if self.can_arrange() && self.files.move_to(to) { self.arranged() }
    }

    pub fn shift_in_order(&mut self, later: bool) {
        if self.can_arrange() && self.files.shift(later) { self.look.reveal = true; self.arranged() }
    }

    /// Saves the order that was just made.
    fn arranged(&mut self) {
        let order = self.files.order.clone();
        match self.history.place.clone() {
            Place::Folder(p) => self.tagger.arrange(p, order),
            // A collection is a list already. What it has that isn't there now goes last.
            Place::Collection(n) => self.change_library(move |l| if let Some(all) = l.collections.get_mut(&n) {
                let place: HashMap<&PathBuf, usize> = order.iter().enumerate().map(|(i, p)| (p, i)).collect();
                all.sort_by_key(|p| place.get(p).copied().unwrap_or(usize::MAX));
            }),
            Place::Computer | Place::Catalog => {}
        }
        self.message.clear();
    }
}
