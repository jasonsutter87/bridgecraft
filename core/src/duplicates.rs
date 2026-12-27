//! Finds photos and videos that are there more than once: the same contents to the last byte,
//! whatever the name or date. Files of one size are compared, so most are never read.
//!
//! The way it works for a person (sets of copies, one to keep, another choice at any time) comes
//! from PhotoSifter, by the same author.
use crate::tr;
use crate::disk as fs;
use crate::entry::{self, ext_of, natural, Entry, Kind};
use crate::fsutil::name_of;
use crate::xmp::Tags;
use crate::{discard, files, meta};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

/// Folders that belong to an app and look like one file to people. Taking a file out would break them.
pub(crate) const PACKAGES: &[&str] = &["photoslibrary", "photolibrary", "migratedphotolibrary", "aplibrary", "lrdata", "lrlibrary", "cocatalog", "cosessiondb", "imovielibrary", "fcpbundle", "tvlibrary", "musiclibrary", "app", "bundle", "framework"];
const PIECE: usize = 256 * 1024;

#[derive(Clone, Debug)]
pub struct Copy {
    pub entry: Entry,
    /// None if they couldn't be read.
    pub tags: Option<Tags>,
}

/// Files with the same contents. There are always two or more, and always one to keep.
#[derive(Clone, Debug)]
pub struct Set { pub copies: Vec<Copy>, keep: usize }

impl Set {
    fn new(mut copies: Vec<Copy>) -> Set {
        copies.sort_by(|a, b| natural(&a.entry.path.to_string_lossy(), &b.entry.path.to_string_lossy()));
        // The one with the most work in it, then the one that looks most like the original.
        // Other apps keep how a RAW photo was developed in its `.xmp` file.
        let worth = |c: &Copy| c.tags.as_ref().map_or(0, |t| usize::from(t.rating != 0) + usize::from(!t.label.is_empty()) + t.keywords.len());
        let keep = (0..copies.len()).min_by_key(|&i| {
            let c = &copies[i];
            (std::cmp::Reverse((worth(c), c.entry.sidecar.map_or(0, |s| s.0))), c.entry.path.components().count(), c.entry.name.chars().count(), i)
        }).unwrap_or(0);
        Set { copies, keep }
    }
    pub fn kept(&self) -> usize { self.keep }
    pub fn keep(&mut self, i: usize) { if i < self.copies.len() { self.keep = i } }
    pub fn going(&self) -> impl Iterator<Item = &Copy> { self.copies.iter().enumerate().filter(|(i, _)| *i != self.keep).map(|(_, c)| c) }
    /// What moving the others to the trash would free, once that is emptied.
    pub fn frees(&self) -> u64 { self.going().map(|c| c.entry.size).sum() }
    /// The same picture can have other stars, labels or keywords beside it.
    pub fn tags_differ(&self) -> bool { self.copies.windows(2).any(|w| w[0].tags != w[1].tags) }
}

#[derive(Clone, Debug, Default)]
pub struct Found {
    pub sets: Vec<Set>,
    /// How many photos and videos there were.
    pub looked: usize,
    /// Left out: their contents aren't on this computer.
    pub online_only: usize,
    /// Files and folders that couldn't be read.
    pub unread: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progress { /// This many photos and videos so far.
    Listing(usize), /// Done, of all that have to be read.
    Comparing(usize, usize) }

/// None if it was stopped.
pub fn find(folder: &Path, inside: bool, stop: &AtomicBool, mut told: impl FnMut(Progress)) -> Option<Found> {
    let mut found = Found::default();
    let mut sizes: BTreeMap<u64, Vec<Entry>> = BTreeMap::new();
    let mut folders = vec![folder.to_path_buf()];
    let mut known = HashSet::new();
    while let Some(dir) = folders.pop() {
        if stop.load(SeqCst) { return None }
        let Ok(all) = entry::list(&dir, false) else { found.unread += 1; continue };
        for e in all {
            // What a link leads to isn't a second file.
            if fs::is_symlink(&e.path) { continue }
            match e.kind {
                Kind::Folder => if inside && !PACKAGES.contains(&ext_of(&e.path).as_str()) { folders.push(e.path) },
                Kind::Image | Kind::Raw | Kind::Layered | Kind::Video => {
                    found.looked += 1;
                    if e.online_only { found.online_only += 1 }
                    else if e.size > 0 && !is_same_file(&e.path, &mut known) { sizes.entry(e.size).or_default().push(e) }
                }
                _ => {}
            }
        }
        told(Progress::Listing(found.looked));
    }
    sizes.retain(|_, same| same.len() > 1);
    let (all, mut done) = (sizes.values().map(Vec::len).sum(), 0);
    for same in sizes.into_values().rev() {
        // By their start, then each with one of every kind so far.
        let mut starts: HashMap<Vec<u8>, Vec<Vec<Entry>>> = HashMap::new();
        for e in same {
            told(Progress::Comparing(done, all));
            done += 1;
            if stop.load(SeqCst) { return None }
            let Ok(start) = start_of(&e.path) else { found.unread += 1; continue };
            let kinds = starts.entry(start).or_default();
            let mut fits = None;
            for (i, k) in kinds.iter().enumerate() {
                match is_equal(&k[0].path, &e.path, stop) { Ok(true) => { fits = Some(i); break } _ if stop.load(SeqCst) => return None, _ => {} }
            }
            match fits { Some(i) => kinds[i].push(e), None => kinds.push(vec![e]) }
        }
        let sets = starts.into_values().flatten().filter(|k| k.len() > 1);
        found.sets.extend(sets.map(|k| Set::new(k.into_iter().map(|entry| Copy { tags: meta::read(&entry.path).ok(), entry }).collect())));
    }
    found.sets.sort_by(|a, b| b.frees().cmp(&a.frees()).then_with(|| natural(&a.copies[0].entry.path.to_string_lossy(), &b.copies[0].entry.path.to_string_lossy())));
    Some(found)
}

/// One file can have two names. Removing one of them would free nothing.
#[cfg(unix)]
fn is_same_file(path: &Path, known: &mut HashSet<(u64, u64)>) -> bool {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(path).is_ok_and(|m| m.nlink() > 1 && !known.insert((m.dev(), m.ino())))
}
#[cfg(not(unix))]
fn is_same_file(_: &Path, _: &mut HashSet<(u64, u64)>) -> bool { false }

fn start_of(path: &Path) -> io::Result<Vec<u8>> {
    const START: u64 = 4096;
    let mut b = vec![];
    files::open(path)?.take(START).read_to_end(&mut b)?;
    Ok(b)
}

fn is_equal(a: &Path, b: &Path, stop: &AtomicBool) -> io::Result<bool> {
    let (mut a, mut b) = (files::open(a)?, files::open(b)?);
    let (mut x, mut y) = (Vec::with_capacity(PIECE), Vec::with_capacity(PIECE));
    loop {
        if stop.load(SeqCst) { return Err(io::ErrorKind::Interrupted.into()) }
        x.clear(); y.clear();
        a.by_ref().take(PIECE as u64).read_to_end(&mut x)?;
        b.by_ref().take(PIECE as u64).read_to_end(&mut y)?;
        if x != y { return Ok(false) }
        if x.is_empty() { return Ok(true) }
    }
}

#[derive(Debug, Default)]
pub struct Cleared {
    /// What went to the trash, and which file was kept for it.
    pub moved: Vec<(PathBuf, PathBuf)>,
    /// Why the others are still there.
    pub problems: Vec<String>,
}

/// Moves all but the kept file of each set to the trash. Each is compared with the kept one
/// again, right before: something could have changed since they were found.
pub fn clear(sets: &[Set]) -> Cleared { clear_with(sets, |p| discard::to_trash(&[p.to_path_buf()])) }

fn clear_with(sets: &[Set], bin: impl Fn(&Path) -> Result<(), String>) -> Cleared {
    let (mut done, stop) = (Cleared::default(), AtomicBool::new(false));
    for s in sets {
        let kept = &s.copies[s.keep].entry.path;
        for c in s.going() {
            let going = &c.entry.path;
            let is_still = going != kept && !fs::is_symlink(kept) && is_equal(kept, going, &stop).unwrap_or(false);
            match if is_still { bin(going) } else { Err(tr!("{name}: it changed since", name = name_of(going))) } {
                Ok(()) => done.moved.push((going.clone(), kept.clone())),
                Err(e) => done.problems.push(e),
            }
        }
    }
    done
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::meta::Edit;

    fn put(dir: &Path, name: &str, held: &[u8]) -> PathBuf {
        let p = dir.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, held).unwrap();
        p
    }
    fn all(dir: &Path, inside: bool) -> Found { find(dir, inside, &AtomicBool::new(false), |_| {}).unwrap() }
    fn names(s: &Set) -> Vec<&str> { s.copies.iter().map(|c| c.entry.name.as_str()).collect() }
    /// Instead of the real trash.
    fn away(p: &Path) -> Result<(), String> { std::fs::remove_file(p).map_err(|e| e.to_string()) }

    #[test]
    fn only_exact_copies_of_photos_and_videos() {
        let d = tempfile::tempdir().unwrap();
        let d = d.path();
        let long = vec![7u8; PIECE * 2 + 5];
        let mut other = long.clone();
        *other.last_mut().unwrap() = 8;
        for (n, held) in [("a.jpg", &long[..]), ("in/deep/b.JPG", &long), ("last byte.jpg", &other), ("c.mp4", b"film"), ("in/d.mov", b"film"), ("same size.mp4", b"flim"), ("empty.png", b""), ("empty 2.png", b""), ("a.txt", b"text"), ("b.txt", b"text"),
            (".hidden.jpg", &long), ("My.photoslibrary/originals/e.jpg", &long)] { put(d, n, held); }
        let found = all(d, true);
        assert_eq!(found.sets.iter().map(names).collect::<Vec<_>>(), [vec!["a.jpg", "b.JPG"], vec!["c.mp4", "d.mov"]], "the largest first");
        assert_eq!((found.looked, found.unread, found.sets[0].frees()), (8, 0, long.len() as u64));
        assert!(all(d, false).sets.is_empty(), "the copies are in other folders");
    }

    #[test]
    fn the_one_with_tags_is_kept_first_and_another_can_be() {
        let d = tempfile::tempdir().unwrap();
        for n in ["a.cr2", "b copy.cr2", "in/c.cr2"] { put(d.path(), n, b"raw"); }
        let kept = |f: &Found| f.sets[0].copies[f.sets[0].kept()].entry.name.clone();
        let found = all(d.path(), true);
        assert!(kept(&found) == "a.cr2" && !found.sets[0].tags_differ());
        // How another app developed it is work as well.
        put(d.path(), "b copy.xmp", crate::xmp::EMPTY.as_bytes());
        assert_eq!(kept(&all(d.path(), true)), "b copy.cr2");
        meta::edit(&d.path().join("in/c.cr2"), &[Edit::Rating(5)]).unwrap();
        let mut found = all(d.path(), true);
        assert!(kept(&found) == "c.cr2" && found.sets[0].tags_differ());
        let s = &mut found.sets[0];
        for i in [1, 99] { s.keep(i); assert_eq!((s.kept(), s.going().count()), (1, 2), "there is always one to keep") }
    }

    #[test]
    fn what_changed_since_stays() {
        let d = tempfile::tempdir().unwrap();
        for n in ["a.jpg", "b.jpg", "c.jpg"] { put(d.path(), n, b"same"); }
        let found = all(d.path(), false);
        put(d.path(), "b.jpg", b"edit");
        let done = clear_with(&found.sets, away);
        assert_eq!((done.moved, done.problems.len()), (vec![(d.path().join("c.jpg"), d.path().join("a.jpg"))], 1));
        assert!(d.path().join("a.jpg").exists() && d.path().join("b.jpg").exists());

        // Without the kept one, nothing goes.
        put(d.path(), "c.jpg", b"same"); put(d.path(), "b.jpg", b"same");
        let found = all(d.path(), false);
        std::fs::remove_file(d.path().join("a.jpg")).unwrap();
        assert!(clear_with(&found.sets, away).moved.is_empty() && d.path().join("b.jpg").exists() && d.path().join("c.jpg").exists());
    }

    #[cfg(unix)]
    #[test]
    fn other_names_of_one_file_are_no_copies() {
        let d = tempfile::tempdir().unwrap();
        let a = put(d.path(), "a.jpg", b"same");
        std::fs::hard_link(&a, d.path().join("b.jpg")).unwrap();
        std::os::unix::fs::symlink(&a, d.path().join("c.jpg")).unwrap();
        std::os::unix::fs::symlink(d.path(), d.path().join("round")).unwrap();
        assert!(all(d.path(), true).sets.is_empty());
    }

    #[test]
    fn it_can_be_stopped_and_leaves_the_cloud_alone() {
        let d = tempfile::tempdir().unwrap();
        for n in ["a.jpg", "b.jpg"] { put(d.path(), n, b"same"); }
        assert!(find(d.path(), true, &AtomicBool::new(true), |_| {}).is_none());
        std::fs::write(d.path().join(".b.jpg.online"), "").unwrap();
        let found = all(d.path(), true);
        assert_eq!((found.sets.len(), found.online_only), (0, 1));
    }
}
