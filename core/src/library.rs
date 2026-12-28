//! Favorites and collections. Collections only point at files; they never move them.
use crate::words::t;
use crate::tr;
use crate::entry::{self, Entry};
use crate::clock::Instant;
use crate::disk::{self as fs, File, TryLockError};
use crate::{attributes, background, files, fsutil, rename::{self, CutOff, Step}};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Room for about a million files.
pub(crate) const LARGEST: u64 = 256 * 1024 * 1024;
/// How long to wait for another copy of BridgeCraft.
pub const PATIENCE: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Library {
    pub favorites: Vec<PathBuf>,
    /// Folders opened lately, newest first.
    pub recent: Vec<PathBuf>,
    pub collections: BTreeMap<String, Vec<PathBuf>>,
    /// Photoshop droplets and other programs that the person added to "Open in".
    pub droplets: Vec<PathBuf>,
    /// Where the color settings are that several computers share.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_folder: Option<PathBuf>,
}

impl Library {
    /// A missing file is an empty library. A damaged one is an error, so the
    /// caller can avoid saving over it.
    pub fn load(file: &Path) -> Result<Library, String> {
        match fsutil::twice(|| files::read(file, LARGEST)) {
            Ok(b) => serde_json::from_slice(&b).map_err(|e| tr!("{name} is damaged: {why}", name = fsutil::name_of(file), why = e)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Library::default()),
            Err(e) => Err(e.to_string()),
        }
    }
    pub fn save(&self, file: &Path) -> Result<(), String> {
        make_home(file)?;
        let b = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        fsutil::replace_private(file, &b).map_err(|e| e.to_string())
    }
    /// Makes one change to the saved library and returns all of it. Another copy
    /// of BridgeCraft may have changed it since we last looked, so it is read
    /// again first, and the two take turns.
    pub fn update(file: &Path, change: impl FnOnce(&mut Library)) -> Result<Library, String> { Library::update_within(PATIENCE, file, change) }
    /// The same, with less time to wait for our turn.
    pub fn update_within(patience: Duration, file: &Path, change: impl FnOnce(&mut Library)) -> Result<Library, String> {
        let _turn = turn(file, patience)?;
        let mut library = Library::load(file)?;
        let before = library.clone();
        change(&mut library);
        if library != before { library.save(file)? }
        Ok(library)
    }
    /// Keeps collections and favorites pointing at files after a rename.
    pub fn follow(&mut self, steps: &[Step]) {
        let new: HashMap<&PathBuf, &PathBuf> = steps.iter().map(|s| (&s.from, &s.to)).collect();
        for p in self.favorites.iter_mut().chain(&mut self.droplets).chain(self.collections.values_mut().flatten()) {
            if let Some(to) = new.get(p) { *p = to.to_path_buf() }
        }
    }
    /// Adds the files a collection doesn't have yet, and says how many. Makes the
    /// collection if there is none by that name.
    pub fn add(&mut self, name: &str, files: &[PathBuf]) -> usize {
        let all = self.collections.entry(name.into()).or_default();
        let mut known: HashSet<&PathBuf> = all.iter().collect();
        let new: Vec<PathBuf> = files.iter().filter(|f| known.insert(f)).cloned().collect();
        let added = new.len();
        all.extend(new);
        added
    }
}

/// Makes the folder for one of BridgeCraft's own files. Which folders someone uses is nobody else's business.
pub(crate) fn make_home(file: &Path) -> Result<(), String> {
    let Some(d) = file.parent().filter(|d| !fs::is_dir(d)) else { return Ok(()) };
    fs::create_dir_all(d).map_err(|e| e.to_string())?;
    attributes::close_to_others(d);
    Ok(())
}

/// Waits until no other copy is changing the library. The turn ends when this is
/// dropped, or when the program ends for any reason.
pub(crate) fn turn(file: &Path, patience: Duration) -> Result<Option<File>, String> {
    let start = Instant::now();
    make_home(file)?;
    let (at, mut how) = (file.with_extension("lock"), File::options());
    attributes::for_us_only(how.write(true).create(true).truncate(true));
    let lock = how.open(&at).map_err(|e| e.to_string())?;
    attributes::close_to_others(&at);
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(Some(lock)),
            Err(TryLockError::WouldBlock) if start.elapsed() < patience => background::pause(Duration::from_millis(5)),
            Err(TryLockError::WouldBlock) => return Err(t("another copy of BridgeCraft is using the library").into()),
            // Some network disks have no locks. Reading it again first still helps there.
            Err(TryLockError::Error(_)) => return Ok(None),
        }
    }
}

/// Somewhere to be: a folder, a collection by name, or the computer, which holds the drives.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place { Folder(PathBuf), Collection(String), Computer, /** All files of the folders that were picked for the catalog. */ Catalog }

/// How the files of a place are shown.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum View { Thumbnails, Filmstrip, Details, List, Map, Timeline }

/// What a place shows: all of a folder, or the files a collection points at.
#[derive(Clone, Debug, PartialEq)]
pub enum Source { Folder(PathBuf), Files(Vec<PathBuf>), /** A folder with the files of all folders inside it. */ Deep(PathBuf) }

impl Place {
    /// Nothing for the computer and the catalog, which only the window shows.
    pub fn source(&self, library: &Library) -> Source {
        match self {
            Place::Folder(p) => Source::Folder(p.clone()),
            Place::Collection(n) => Source::Files(library.collections.get(n).cloned().unwrap_or_default()),
            Place::Computer | Place::Catalog => Source::Files(vec![]),
        }
    }
}

impl Source {
    /// The same as `list`, and a rename that was cut off if this is a folder with one.
    /// `home` is BridgeCraft's own folder.
    pub fn open(&self, with_hidden: bool, home: &Path) -> io::Result<(Vec<Entry>, Option<CutOff>)> {
        let Source::Folder(p) = self else { return self.list(with_hidden).map(|all| (all, None)) };
        entry::list_all(p, with_hidden).map(|(all, ours)| (all, rename::cut_off(p, &ours, home)))
    }
    /// What is there now, in no particular order, and with hidden files if asked for.
    /// A collection skips files that are gone.
    pub fn list(&self, with_hidden: bool) -> io::Result<Vec<Entry>> {
        match self {
            Source::Folder(p) => entry::list(p, with_hidden),
            Source::Deep(p) => crate::deep::list(p, with_hidden, &Default::default(), |_| {}),
            Source::Files(files) => Ok(files.iter().filter_map(|p| entry::load(p)).filter(|e| with_hidden || !e.hidden).collect()),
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
    /// Would take minutes if each file were looked for in a list of the others.
    #[test]
    fn a_collection_can_be_very_large() {
        let files: Vec<PathBuf> = (0..100_000).map(|n| format!("/photos/{n}").into()).collect();
        let mut l = Library::default();
        assert_eq!((l.add("All", &files), l.add("All", &files[5..]), l.collections["All"].len()), (100_000, 0, 100_000));
        assert_eq!(l.add("Twice", &["a".into(), "a".into()]), 1);
        l.follow(&files.iter().map(|f| Step { from: f.clone(), to: f.with_extension("jpg") }).collect::<Vec<_>>());
        assert_eq!(l.collections["All"][99_999], Path::new("/photos/99999.jpg"));
    }
}
