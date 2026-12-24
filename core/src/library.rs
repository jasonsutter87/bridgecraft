//! Favorites and collections. Collections only point at files; they never move them.
use crate::{fsutil, rename::Step};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Library {
    pub favorites: Vec<PathBuf>,
    /// Folders opened lately, newest first.
    pub recent: Vec<PathBuf>,
    pub collections: BTreeMap<String, Vec<PathBuf>>,
}

impl Library {
    /// A missing file is an empty library. A damaged one is an error, so the
    /// caller can avoid saving over it.
    pub fn load(file: &Path) -> Result<Library, String> {
        match fs::read(file) {
            Ok(b) => serde_json::from_slice(&b).map_err(|e| format!("{} is damaged: {e}", file.display())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Library::default()),
            Err(e) => Err(e.to_string()),
        }
    }
    pub fn save(&self, file: &Path) -> Result<(), String> {
        if let Some(d) = file.parent() { fs::create_dir_all(d).map_err(|e| e.to_string())? }
        let b = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        fsutil::replace(file, &b).map_err(|e| e.to_string())
    }
    /// Keeps collections and favorites pointing at files after a rename.
    pub fn follow(&mut self, steps: &[Step]) {
        for p in self.favorites.iter_mut().chain(self.collections.values_mut().flatten()) {
            if let Some(s) = steps.iter().find(|s| s.from == *p) { *p = s.to.clone() }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn follows_a_swap() {
        let step = |a: &str, b: &str| Step { from: a.into(), to: b.into() };
        let mut l = Library { favorites: vec!["a".into(), "b".into()], ..Default::default() };
        l.follow(&[step("a", "b"), step("b", "a")]);
        assert_eq!(l.favorites, [PathBuf::from("b"), PathBuf::from("a")]);
    }
}
