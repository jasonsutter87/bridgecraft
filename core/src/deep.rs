//! All files of a folder and of the folders inside it, in one list. Links aren't followed, so
//! nothing can lead around in circles, and nothing is opened, so nothing is downloaded.
use crate::disk as fs;
use crate::duplicates::PACKAGES;
use crate::entry::{self, ext_of, Entry, Kind};
use std::collections::VecDeque;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

/// The nearest folders come first. `told` hears of each folder's files, and what was found by then
/// is the answer when `stop` is set. A folder inside that can't be read is passed over.
pub fn list(top: &Path, with_hidden: bool, stop: &AtomicBool, mut told: impl FnMut(&[Entry])) -> io::Result<Vec<Entry>> {
    let mut out = vec![];
    let mut folders = VecDeque::from([(top.to_path_buf(), false)]);
    while let Some((dir, hidden)) = folders.pop_front() {
        if stop.load(SeqCst) { break }
        let all = match entry::list(&dir, with_hidden) { Err(e) if dir == top => return Err(e), Err(_) => continue, Ok(all) => all };
        let from = out.len();
        for e in all {
            if e.kind == Kind::Folder {
                if !fs::is_symlink(&e.path) && !PACKAGES.contains(&ext_of(&e.path).as_str()) { folders.push_back((e.path, hidden || e.hidden)) }
            } else {
                // What is in a hidden folder is hidden as well.
                out.push(Entry { hidden: hidden || e.hidden, ..e });
            }
        }
        if out.len() > from { told(&out[from..]) }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    fn names(all: &[Entry]) -> Vec<String> { let mut v: Vec<_> = all.iter().map(|e| e.name.clone()).collect(); v.sort(); v }

    #[test]
    fn files_of_all_folders_and_no_circles() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        for n in ["a/b/c", "Photos.photoslibrary", ".secret/in"] { fs::create_dir_all(p.join(n)).unwrap() }
        for n in ["1.jpg", "a/1.jpg", "a/2.pdf", "a/2.xmp", "a/b/c/3.nef", "Photos.photoslibrary/x.jpg", ".secret/in/4.jpg"] { fs::write(p.join(n), "x").unwrap() }
        #[cfg(unix)]
        { std::os::unix::fs::symlink(p, p.join("a/round")).unwrap(); std::os::unix::fs::symlink(p.join("a"), p.join("again")).unwrap() }
        let go = AtomicBool::new(false);
        let mut heard = 0;
        let all = list(p, false, &go, |new| heard += new.len()).unwrap();
        assert_eq!((names(&all), heard), (["1.jpg", "1.jpg", "2.pdf", "3.nef"].map(String::from).into(), 4));
        assert!(all.iter().all(|e| !e.hidden));
        #[cfg(unix)]
        {
            let all = list(p, true, &go, |_| {}).unwrap();
            assert!(all.iter().any(|e| e.name == "4.jpg" && e.hidden), "its folder is hidden");
        }
        assert!(list(&p.join("none"), false, &go, |_| {}).is_err());
        for by in [entry::SortBy::Name, entry::SortBy::Size] {
            let (mut one, mut other) = (all.clone(), all.iter().rev().cloned().collect::<Vec<_>>());
            for v in [&mut one, &mut other] { entry::sort(v, by, false) }
            assert_eq!(one, other, "the same order, whatever comes first");
        }
        let stop = AtomicBool::new(false);
        let some = list(p, false, &stop, |_| stop.store(true, SeqCst)).unwrap();
        assert_eq!(names(&some), ["1.jpg"], "what was found by then");
    }
}
