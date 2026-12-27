//! The same color settings on every computer of a studio: Adobe's settings files (.csf) and the ICC
//! profiles they name, from a folder that all of them can reach. Nothing changes before someone says
//! so, and what was there is kept, because wrong settings can spoil a print job.
//!
//! Which settings an Adobe app uses is chosen in that app, under Edit > Color Settings. We only
//! bring the files that it then offers.
use crate::{disk as fs, files, fsutil, library};
use serde::{Deserialize, Serialize};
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

/// A file that was brought: what was written, as a checksum, and whether there was one before.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Wrote { name: String, sum: u32, replaced: bool }

/// What bringing them did, and all that it takes to undo it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Brought {
    done: Vec<Wrote>,
    pub failed: Vec<(String, String)>,
    /// The folder that holds what was there, if anything was.
    kept: Option<PathBuf>,
}
impl Brought { pub fn count(&self) -> usize { self.done.len() } }

fn note(keep: &Path) -> PathBuf { keep.join("last.json") }
/// The last time, if it can still be undone.
pub fn last(keep: &Path) -> Option<Brought> {
    const LONGEST: u64 = 1024 * 1024;
    serde_json::from_slice(&files::read(&note(keep), LONGEST).ok()?).ok().filter(|b: &Brought| b.count() > 0)
}

/// Copies the files with these names. What they replace goes into a new folder in `keep` first, and
/// if that fails the file stays as it is.
pub fn bring(shared: &Path, here: &Places, names: &[String], keep: &Path) -> Brought {
    let mut out = Brought::default();
    for name in names {
        match bring_one(shared, here, name, keep, &mut out) { Ok(w) => out.done.push(w), Err(why) => out.failed.push((name.clone(), why)) }
    }
    out
}
fn bring_one(shared: &Path, here: &Places, name: &str, keep: &Path, sofar: &mut Brought) -> Result<Wrote, String> {
    let plain = |e: io::Error| e.to_string();
    // A name and not a path, whoever wrote the folder.
    if Path::new(name).file_name().is_none_or(|n| n != name) { return Err("that isn't a file name".into()) }
    let own = here.of_file(name).ok_or("it is neither color settings nor a profile")?;
    let new = wanted(&shared.join(name)).ok_or("it can't be read, or isn't what its name says")?;
    let replaced = fsutil::is_taken(&own);
    if replaced {
        let folder = match &sofar.kept { Some(k) => k.clone(), None => {
            fs::create_dir_all(keep).map_err(plain)?;
            let k = fsutil::free_name(keep, "before".as_ref());
            fs::create_dir(&k).map_err(plain)?;
            sofar.kept.insert(k).clone()
        } };
        fsutil::copy_new(&own, &folder.join(name)).map_err(plain)?;
    }
    let wrote = Wrote { name: name.into(), sum: crc32fast::hash(&new), replaced };
    // Written down before it happens, so that a crash in between can be undone too.
    let mut noted = sofar.clone();
    noted.done.push(wrote.clone());
    library::make_home(&note(keep))?;
    fsutil::replace(&note(keep), &serde_json::to_vec(&noted).map_err(|e| e.to_string())?).map_err(plain)?;
    if let Some(d) = own.parent() { fs::create_dir_all(d).map_err(plain)? }
    fsutil::replace(&own, &new).map_err(plain)?;
    Ok(wrote)
}

/// Puts back what was there before the last time. A file that someone changed since then is left
/// alone and named. What was kept stays in `keep`.
pub fn take_back(here: &Places, keep: &Path) -> Vec<String> {
    let Some(brought) = last(keep) else { return vec![] };
    let mut left = vec![];
    for w in &brought.done {
        let Some(own) = here.of_file(&w.name).filter(|_| Path::new(&w.name).file_name().is_some_and(|n| n == w.name.as_str())) else { continue };
        let ours = files::read(&own, LARGEST).is_ok_and(|b| crc32fast::hash(&b) == w.sum);
        let old = brought.kept.as_ref().filter(|_| w.replaced).map(|k| k.join(&w.name));
        let done = ours && match old {
            // If the kept one is gone, the new one is better than none.
            Some(o) => files::read(&o, LARGEST).and_then(|b| fsutil::replace(&own, &b)).is_ok(),
            None => !w.replaced && fsutil::remove_if_there(&own).is_ok(),
        };
        if !done { left.push(w.name.clone()) }
    }
    let _ = fsutil::remove_if_there(&note(keep));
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
        assert_eq!(take_back(&s.here, &s.keep), names(&[]));
        assert!(last(&s.keep).is_none(), "only once");
        assert!(fs::read(&own).unwrap() == b"old" && !s.here.profiles.join("Press.icc").exists());
    }

    #[test]
    fn newer_ones_in_the_shared_folder_are_no_obstacle() {
        let s = studio();
        fs::create_dir_all(&s.here.settings).unwrap();
        let own = s.here.settings.join("House.csf");
        fs::write(&own, "old").unwrap();
        bring(&s.shared, &s.here, &names(&["House.csf"]), &s.keep);
        fs::write(s.shared.join("House.csf"), "even newer").unwrap();
        assert_eq!((take_back(&s.here, &s.keep), fs::read(&own).unwrap()), (vec![], b"old".to_vec()));
    }

    #[test]
    fn a_note_that_someone_changed_leads_nowhere_else() {
        let s = studio();
        let other = s._d.path().join("other.csf");
        fs::write(&other, "x").unwrap();
        fs::create_dir_all(&s.keep).unwrap();
        fs::create_dir_all(&s.here.settings).unwrap();
        let w = Wrote { name: "../../other.csf".into(), sum: crc32fast::hash(b"x"), replaced: false };
        fs::write(note(&s.keep), serde_json::to_vec(&Brought { done: vec![w], ..Default::default() }).unwrap()).unwrap();
        take_back(&s.here, &s.keep);
        assert!(other.exists());
    }

    #[test]
    fn a_change_made_since_then_stays() {
        let s = studio();
        assert_eq!(bring(&s.shared, &s.here, &names(&["House.csf"]), &s.keep).count(), 1);
        fs::write(s.here.settings.join("House.csf"), "someone's own").unwrap();
        assert_eq!(take_back(&s.here, &s.keep), names(&["House.csf"]));
        assert_eq!(fs::read(s.here.settings.join("House.csf")).unwrap(), b"someone's own");
    }

    #[test]
    fn without_the_kept_one_the_new_one_stays() {
        let s = studio();
        fs::create_dir_all(&s.here.settings).unwrap();
        fs::write(s.here.settings.join("House.csf"), "old").unwrap();
        bring(&s.shared, &s.here, &names(&["House.csf"]), &s.keep);
        fs::remove_dir_all(last(&s.keep).unwrap().kept.unwrap()).unwrap();
        assert_eq!(take_back(&s.here, &s.keep), names(&["House.csf"]));
        assert_eq!(fs::read(s.here.settings.join("House.csf")).unwrap(), b"new");
    }

    #[test]
    fn nothing_lands_anywhere_else() {
        let s = studio();
        fs::write(s._d.path().join("out.csf"), "x").unwrap();
        let b = bring(&s.shared, &s.here, &names(&["../out.csf", "notes.txt", "Fake.icc", "gone.csf", ""]), &s.keep);
        assert!(b.count() == 0 && b.failed.len() == 5 && !s.here.settings.exists() && !s.here.profiles.exists());
    }
}
