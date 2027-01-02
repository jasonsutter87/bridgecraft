//! Finds folders by name, and counts the photos in them, for the folder tree. Only names are
//! looked at: no file is opened or asked about, so this is quick, and nothing is downloaded.
use crate::disk as fs;
use crate::duplicates::PACKAGES;
use crate::entry::{ext_of, hidden, is_ours, Kind};
use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

/// How many folders are looked at in one go, and how deep in each other. No computer of a person has more, but a
/// server can make up new ones for ever.
const MOST_FOLDERS: usize = if cfg!(test) { 60 } else { 500_000 };
const DEEPEST: usize = if cfg!(test) { 20 } else { 100 };

/// How many photos a folder has itself, and the folders inside it, without links.
fn level(dir: &Path, with_hidden: bool) -> io::Result<(usize, Vec<PathBuf>)> {
    let (mut photos, mut folders) = (0, vec![]);
    for item in fs::read_dir(dir)?.flatten() {
        let (name, path) = (item.file_name(), item.path());
        if is_ours(&name) || !with_hidden && name.as_encoded_bytes().starts_with(b".") { continue }
        let Ok(kind) = item.file_type() else { continue };
        if !kind.is_dir() { photos += usize::from(Kind::of(&path).is_photo()) }
        // Such as `Library` on a Mac and `AppData` on Windows.
        else if (with_hidden || !hidden(&name, || item.metadata())) && !PACKAGES.contains(&ext_of(&path).as_str()) { folders.push(path) }
    }
    Ok((photos, folders))
}

/// The photos in this folder itself.
pub fn photos(dir: &Path, with_hidden: bool) -> io::Result<usize> { level(dir, with_hidden).map(|l| l.0) }

/// Goes through all folders inside these, the nearest first, until `each` says to stop. One that can't be read is passed over.
/// One that it may not `enter` is told of with no photos, and isn't read.
fn walk(tops: Vec<PathBuf>, with_hidden: bool, stop: &AtomicBool, enter: impl Fn(&Path) -> bool, mut each: impl FnMut(&Path, usize) -> bool) {
    let tops_inside = |p: &PathBuf| tops.iter().any(|t| t != p && p.starts_with(t));
    let mut to_do: VecDeque<(usize, PathBuf)> = tops.iter().filter(|p| !tops_inside(p)).map(|p| (0, p.clone())).collect();
    let mut left = MOST_FOLDERS;
    while let Some((deep, dir)) = to_do.pop_front() {
        if stop.load(SeqCst) { return }
        if !enter(&dir) { if each(&dir, 0) { continue } else { return } }
        let Ok((photos, folders)) = level(&dir, with_hidden) else { continue };
        if !each(&dir, photos) { return }
        if deep == DEEPEST { continue }
        // Those that wait count as well, since each takes memory.
        let more = folders.len().min(left);
        left -= more;
        to_do.extend(folders.into_iter().take(more).map(|f| (deep + 1, f)));
    }
}

/// The photos in this folder and in all folders inside it. `None` if it was stopped.
pub fn photos_inside(dir: &Path, with_hidden: bool, stop: &AtomicBool) -> Option<usize> {
    let mut all = 0;
    walk(vec![dir.into()], with_hidden, stop, |_| true, |_, n| { all += n; true });
    (!stop.load(SeqCst)).then_some(all)
}

/// Tells of each folder in these whose name has the words, in any case. With a slash in them, they are looked for in the whole path.
/// Folders that it may not `enter` can be found by name, but what is inside them isn't looked at.
pub fn find(tops: Vec<PathBuf>, words: &str, with_hidden: bool, stop: &AtomicBool, enter: impl Fn(&Path) -> bool, mut found: impl FnMut(&Path) -> bool) {
    let words = words.trim().to_lowercase();
    let in_path = words.contains(std::path::is_separator);
    let fits = |p: &Path| {
        let text = if in_path { Some(p.as_os_str()) } else { p.file_name() };
        text.is_some_and(|t| t.to_string_lossy().to_lowercase().contains(&words))
    };
    walk(tops, with_hidden, stop, enter, |p, _| !fits(p) || found(p));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        for n in ["Trips/Rome 2024/raw", "Trips/oslo", ".rome", "rome.app/in", "work"] { std::fs::create_dir_all(d.path().join(n)).unwrap() }
        for n in ["a.jpg", "Trips/b.JPG", "Trips/notes.txt", "Trips/.c.jpg", "Trips/Rome 2024/d.png", "Trips/Rome 2024/raw/e.cr3", "Trips/Rome 2024/raw/e.xmp", "rome.app/in/f.jpg"] { std::fs::write(d.path().join(n), "x").unwrap() }
        d
    }
    fn found(tops: &[&Path], words: &str, hidden: bool) -> Vec<String> {
        let mut all = vec![];
        find(tops.iter().map(|p| p.to_path_buf()).collect(), words, hidden, &AtomicBool::new(false), |_| true, |p| { all.push(p.file_name().unwrap().to_string_lossy().into_owned()); true });
        all.sort();
        all
    }

    #[test]
    fn photos_are_counted_by_name() {
        let d = tree();
        let trips = d.path().join("Trips");
        assert_eq!((photos(&trips, false).unwrap(), photos(&trips, true).unwrap(), photos(&d.path().join("work"), false).unwrap()), (1, 2, 0));
        assert!(photos(&d.path().join("none"), false).is_err());
        let go = AtomicBool::new(false);
        assert_eq!((photos_inside(&trips, false, &go), photos_inside(d.path(), false, &go)), (Some(3), Some(4)), "not those of an app");
        assert_eq!(photos_inside(d.path(), false, &AtomicBool::new(true)), None);
    }

    #[test]
    fn folders_without_end_have_one() {
        let (deep, many) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::create_dir_all((0..DEEPEST + 5).fold(deep.path().to_path_buf(), |p, _| p.join("d"))).unwrap();
        for n in 0..MOST_FOLDERS + 5 { std::fs::create_dir(many.path().join(format!("d{n}"))).unwrap() }
        assert_eq!((found(&[deep.path()], "d", false).iter().filter(|n| *n == "d").count(), found(&[many.path()], "d", false).iter().filter(|n| n.starts_with('d')).count()), (DEEPEST, MOST_FOLDERS));
    }

    #[test]
    fn folders_are_found_by_name_or_path_and_only_once() {
        let d = tree();
        let trips = d.path().join("Trips");
        assert_eq!(found(&[d.path(), &trips], "ROME", false), ["Rome 2024"]);
        assert_eq!(found(&[d.path()], "rome", true), [".rome", "Rome 2024"]);
        let slash = std::path::MAIN_SEPARATOR;
        assert_eq!(found(&[d.path()], &format!("trips{slash}rome"), false), ["Rome 2024", "raw"]);
        let mut n = 0;
        find(vec![d.path().into()], "o", false, &AtomicBool::new(false), |_| true, |_| { n += 1; n < 2 });
        assert_eq!(n, 2, "ends when there are enough");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(d.path(), trips.join("rome again")).unwrap();
            assert_eq!(found(&[d.path()], "rome", false), ["Rome 2024"], "links could lead around in circles");
        }
    }

    #[test]
    fn folders_that_may_not_be_entered_are_found_by_name_only() {
        let d = tree();
        let trips = d.path().join("Trips");
        let mut all = vec![];
        find(vec![d.path().into()], "r", false, &AtomicBool::new(false), |p| p != trips, |p| { all.push(p.strip_prefix(d.path()).unwrap().to_path_buf()); true });
        assert!(all.contains(&"Trips".into()) && all.contains(&"work".into()), "{all:?}");
        assert!(!all.iter().any(|p| p.starts_with("Trips") && *p != Path::new("Trips")), "nothing inside it, such as Rome 2024 or raw: {all:?}");
    }
}
