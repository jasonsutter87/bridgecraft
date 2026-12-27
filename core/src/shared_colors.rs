//! The same color settings on every computer of a studio: Adobe's settings files (.csf) and the ICC
//! profiles they name, from a folder that all of them can reach. Nothing changes before someone says
//! so, and what was there is kept, because wrong settings can spoil a print job.
//!
//! Which settings an Adobe app uses is chosen in that app, under Edit > Color Settings. We only
//! bring the files that it then offers.
use crate::{disk as fs, files, fsutil, library};
use std::io;
use std::path::{Path, PathBuf};

/// The largest profiles for printing are about 10 MB.
const LARGEST: u64 = 64 * 1024 * 1024;
/// More than this isn't a folder of color settings.
const MOST: usize = 500;

/// Where the Adobe apps of one person look for these files.
#[derive(Clone, Debug, PartialEq)]
pub struct Places { pub settings: PathBuf, pub profiles: PathBuf }
impl Places {
    /// `None` on Linux, which has no Adobe apps.
    pub fn of(home: &Path) -> Option<Places> {
        let color = if cfg!(target_os = "macos") { home.join("Library/Application Support/Adobe/Color") }
            else if cfg!(windows) { std::env::var_os("APPDATA").map_or_else(|| home.join("AppData/Roaming"), PathBuf::from).join("Adobe/Color") }
            else { return None };
        Some(Places { settings: color.join("Settings"), profiles: color.join("Profiles") })
    }
    fn of_file(&self, name: &str) -> Option<PathBuf> {
        match Path::new(name).extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "csf" => Some(self.settings.join(name)),
            "icc" | "icm" => Some(self.profiles.join(name)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State { Missing, Different, Same, /** It can't be read, or isn't what its name says. */ Unusable }
#[derive(Clone, Debug, PartialEq)]
pub struct Item { pub name: String, pub state: State }

/// Compares what the shared folder has with this computer, by name. Looks into no folders inside.
pub fn compare(shared: &Path, here: &Places) -> io::Result<Vec<Item>> {
    let mut all = vec![];
    for e in fs::read_dir(shared)?.flatten() {
        let Some(name) = e.file_name().to_str().map(str::to_owned) else { continue };
        let Some(own) = here.of_file(&name).filter(|_| !name.starts_with('.')) else { continue };
        if all.len() == MOST { return Err(io::Error::other("there are too many files in it")) }
        let state = match wanted(&e.path()) {
            None => State::Unusable,
            Some(_) if !fsutil::is_taken(&own) => State::Missing,
            Some(b) => if files::read(&own, LARGEST).is_ok_and(|o| o == b) { State::Same } else { State::Different },
        };
        all.push(Item { name, state });
    }
    all.sort_by_key(|i| i.name.to_lowercase());
    Ok(all)
}

/// The contents of a file, if it can be what its name says. A profile has "acsp" at a fixed place.
fn wanted(file: &Path) -> Option<Vec<u8>> {
    const MARK: std::ops::Range<usize> = 36..40;
    let b = files::read(file, LARGEST).ok()?;
    let is_profile = !file.extension()?.eq_ignore_ascii_case("csf");
    (!b.is_empty() && (!is_profile || b.get(MARK) == Some(b"acsp"))).then_some(b)
}

/// What bringing them did, and how to take that back.
#[derive(Debug, Default, PartialEq)]
pub struct Brought { pub done: Vec<String>, pub failed: Vec<(String, String)>, /** Holds what was there, if anything was. */ kept: Option<PathBuf>, /** Of `done`, those that were there before. */ replaced: Vec<String> }

/// Copies the files with these names. What they replace goes into a new folder in `keep` first, and
/// if that fails the file stays as it is.
pub fn bring(shared: &Path, here: &Places, names: &[String], keep: &Path) -> Brought {
    let mut out = Brought::default();
    for name in names {
        match bring_one(shared, here, name, keep, &mut out.kept) { Ok(was) => { if was { out.replaced.push(name.clone()) } out.done.push(name.clone()) } Err(why) => out.failed.push((name.clone(), why)) }
    }
    out
}
/// True if there was one before.
fn bring_one(shared: &Path, here: &Places, name: &str, keep: &Path, kept: &mut Option<PathBuf>) -> Result<bool, String> {
    let plain = |e: io::Error| e.to_string();
    // A name and not a path, whoever wrote the folder.
    if Path::new(name).file_name().is_none_or(|n| n != name) { return Err("that isn't a file name".into()) }
    let own = here.of_file(name).ok_or("it is neither color settings nor a profile")?;
    let new = wanted(&shared.join(name)).ok_or("it can't be read, or isn't what its name says")?;
    let was = fsutil::is_taken(&own);
    if was {
        let folder = match kept { Some(k) => k.clone(), None => {
            fs::create_dir_all(keep).map_err(plain)?;
            let k = fsutil::free_name(keep, "before".as_ref());
            fs::create_dir(&k).map_err(plain)?;
            kept.insert(k).clone()
        } };
        fsutil::copy_new(&own, &folder.join(name)).map_err(plain)?;
    }
    library::make_home(&own)?;
    fsutil::replace(&own, &new).map_err(plain)?;
    Ok(was)
}

/// Puts back what was there before. A file that someone changed since then is left alone and named.
pub fn take_back(shared: &Path, here: &Places, brought: &Brought) -> Vec<String> {
    let mut left = vec![];
    for name in &brought.done {
        let Some(own) = here.of_file(name) else { continue };
        let ours = files::read(&own, LARGEST).ok().is_some_and(|b| wanted(&shared.join(name)).is_none_or(|s| s == b));
        let old = brought.kept.as_ref().filter(|_| brought.replaced.contains(name)).map(|k| k.join(name));
        let done = ours && match old {
            // If the kept one is gone, the new one is better than none.
            Some(o) => files::read(&o, LARGEST).and_then(|b| fsutil::replace(&own, &b)).is_ok(),
            None => fsutil::remove_if_there(&own).is_ok(),
        };
        if !done { left.push(name.clone()) }
    }
    left
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Studio { _d: tempfile::TempDir, shared: PathBuf, here: Places, keep: PathBuf }
    fn studio() -> Studio {
        let d = tempfile::tempdir().unwrap();
        let at = |n: &str| d.path().join(n);
        fs::create_dir(at("shared")).unwrap();
        let s = Studio { shared: at("shared"), here: Places { settings: at("mine/Settings"), profiles: at("mine/Profiles") }, keep: at("keep"), _d: d };
        for (n, b) in [("House.csf", b"new".to_vec()), ("Press.icc", profile(1)), ("Paper.ICM", profile(2)), ("notes.txt", vec![1]), (".hidden.csf", vec![1]), ("Fake.icc", b"not a profile".to_vec())] { fs::write(s.shared.join(n), b).unwrap() }
        s
    }
    fn profile(n: u8) -> Vec<u8> { let mut b = vec![n; 60]; b[36..40].copy_from_slice(b"acsp"); b }
    fn states(s: &Studio) -> Vec<(String, State)> { compare(&s.shared, &s.here).unwrap().into_iter().map(|i| (i.name, i.state)).collect() }
    fn names(all: &[&str]) -> Vec<String> { all.iter().map(|n| n.to_string()).collect() }

    #[test]
    fn it_says_what_differs_and_changes_nothing() {
        let s = studio();
        fs::create_dir_all(&s.here.settings).unwrap();
        fs::write(s.here.settings.join("House.csf"), "old").unwrap();
        let is = |n: &str, st| (n.to_owned(), st);
        assert_eq!(states(&s), [is("Fake.icc", State::Unusable), is("House.csf", State::Different), is("Paper.ICM", State::Missing), is("Press.icc", State::Missing)]);
        assert!(!s.here.profiles.exists() && !s.keep.exists());
    }

    #[test]
    fn what_was_there_comes_back() {
        let s = studio();
        fs::create_dir_all(&s.here.settings).unwrap();
        let own = s.here.settings.join("House.csf");
        fs::write(&own, "old").unwrap();
        let b = bring(&s.shared, &s.here, &names(&["House.csf", "Press.icc"]), &s.keep);
        assert!(b.failed.is_empty() && fs::read(&own).unwrap() == b"new" && s.here.profiles.join("Press.icc").exists());
        assert_eq!(states(&s).iter().filter(|i| i.1 == State::Same).count(), 2);
        assert_eq!(take_back(&s.shared, &s.here, &b), names(&[]));
        assert!(fs::read(&own).unwrap() == b"old" && !s.here.profiles.join("Press.icc").exists());
    }

    #[test]
    fn a_change_made_since_then_stays() {
        let s = studio();
        let b = bring(&s.shared, &s.here, &names(&["House.csf"]), &s.keep);
        fs::write(s.here.settings.join("House.csf"), "someone's own").unwrap();
        assert_eq!(take_back(&s.shared, &s.here, &b), names(&["House.csf"]));
        assert_eq!(fs::read(s.here.settings.join("House.csf")).unwrap(), b"someone's own");
    }

    #[test]
    fn without_the_kept_one_the_new_one_stays() {
        let s = studio();
        fs::create_dir_all(&s.here.settings).unwrap();
        fs::write(s.here.settings.join("House.csf"), "old").unwrap();
        let b = bring(&s.shared, &s.here, &names(&["House.csf"]), &s.keep);
        fs::remove_dir_all(&s.keep).unwrap();
        assert_eq!(take_back(&s.shared, &s.here, &b), names(&["House.csf"]));
        assert_eq!(fs::read(s.here.settings.join("House.csf")).unwrap(), b"new");
    }

    #[test]
    fn nothing_lands_anywhere_else() {
        let s = studio();
        fs::write(s._d.path().join("out.csf"), "x").unwrap();
        let b = bring(&s.shared, &s.here, &names(&["../out.csf", "notes.txt", "Fake.icc", "gone.csf", ""]), &s.keep);
        assert!(b.done.is_empty() && b.failed.len() == 5 && !s.here.settings.exists() && !s.here.profiles.exists());
    }
}
