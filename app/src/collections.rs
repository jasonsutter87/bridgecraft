//! Favorites and collections. They only name files, and never touch them.
use crate::app::Bridge;
use bridgecraft_core::library::Place;
use std::path::{Path, PathBuf};

/// Takes a path out of one of the library's lists, or puts it at the end of it.
pub fn set_listed(list: &mut Vec<PathBuf>, p: &Path, listed: bool) {
    list.retain(|x| x != p);
    if listed { list.push(p.into()) }
}

impl Bridge {
    pub fn toggle_favorite(&mut self, p: PathBuf) {
        let had = self.library.favorites.contains(&p);
        self.change_library(move |l| set_listed(&mut l.favorites, &p, !had));
    }

    /// One without a name isn't made.
    pub fn new_collection(&mut self, name: &str) {
        if !name.trim().is_empty() { self.add_to(name.trim()) }
    }

    /// Makes the collection if there is none by that name.
    pub fn add_to(&mut self, name: &str) {
        let files = self.files.selected_files();
        let name = name.to_owned();
        self.change_library(move |l| { l.add(&name, &files); });
    }

    pub fn take_out(&mut self) {
        let Place::Collection(n) = self.history.place.clone() else { return };
        let going = self.files.selected.clone();
        self.change_library(move |l| if let Some(c) = l.collections.get_mut(&n) { c.retain(|p| !going.contains(p)) });
        self.load();
    }

    pub fn delete_collection(&mut self, name: String) {
        let gone = Place::Collection(name.clone());
        self.change_library(move |l| { l.collections.remove(&name); });
        self.history.forget(|p| *p == gone);
        if self.history.place == gone { self.history.place = Place::Folder(self.home.clone()); self.enter() }
    }
}
