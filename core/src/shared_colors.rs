//! The same color settings on every computer of a studio: Adobe's settings files (.csf) and the ICC
//! profiles they name, from a folder that all of them can reach. Nothing changes before someone says
//! so, and what was there is kept, because wrong settings can spoil a print job.
//!
//! Which settings an Adobe app uses is chosen in that app, under Edit > Color Settings. We only
//! bring the files that it then offers.
use crate::words::t;
use crate::{disk as fs, files, fsutil, library};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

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
        if all.len() == MOST { return Err(io::Error::other(t("there are too many files in it"))) }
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
    // It could lead to anything on this computer.
    if fs::is_symlink(file) { return None }
    let b = files::read(file, LARGEST).ok()?;
    let is_profile = !file.extension()?.eq_ignore_ascii_case("csf");
    (!b.is_empty() && (!is_profile || b.get(MARK) == Some(b"acsp"))).then_some(b)
}

/// A file that was brought: what was written, as a checksum, and whether there was one before.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Wrote { name: String, sum: u32, replaced: bool }

/// One time that files were brought, and all that it takes to undo it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Time { done: Vec<Wrote>, /** The folder in `keep` that holds what was there. No two times share one. */ kept: String }

/// What bringing them did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Brought { pub count: usize, pub failed: Vec<(String, String)> }

/// What putting them back did not do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Back { /** Someone changed them since then, or the old ones are gone. */ pub left: Vec<String>, /** With the reason. These can be tried again. */ pub failed: Vec<(String, String)> }

fn note(keep: &Path) -> PathBuf { keep.join("last.json") }
/// The times that can still be undone, the last one at the end. None if the note can't be read.
fn times(keep: &Path) -> Vec<Time> { read_times(keep).unwrap_or_default() }
fn read_times(keep: &Path) -> io::Result<Vec<Time>> {
    const LONGEST: u64 = 4 * 1024 * 1024;
    match files::read(&note(keep), LONGEST) {
        Ok(b) => Ok(serde_json::from_slice(&b)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e),
    }
}
/// A note that can't be read makes room for a new one. It says which folder holds what, so it is
/// kept for whoever wants to look by hand.
fn set_aside(keep: &Path) -> io::Result<()> {
    if read_times(keep).is_ok() { return Ok(()) }
    let place = (1..).map(|n| keep.join(fsutil::with_number("damaged.json", n))).find(|p| !fsutil::is_taken(p)).unwrap_or_default();
    fsutil::rename_new(&note(keep), &place)
}
/// One window at a time, or two would write over each other's note.
fn turn(keep: &Path) -> Result<impl Sized, String> { library::turn(&note(keep), Duration::from_secs(10)) }
pub fn can_undo(keep: &Path) -> bool { !times(keep).is_empty() }
/// Notes how this time stands now. The others stay as they are.
fn write_down(keep: &Path, time: &Time) -> Result<(), String> {
    const MOST_TIMES: usize = 50;
    let mut all = times(keep);
    match all.iter().position(|t| t.kept == time.kept) {
        Some(i) if time.done.is_empty() => { all.remove(i); }
        Some(i) => all[i] = time.clone(),
        None if time.done.is_empty() => return Ok(()),
        None => all.push(time.clone()),
    }
    all.drain(..all.len().saturating_sub(MOST_TIMES));
    if all.is_empty() { return fsutil::remove_if_there(&note(keep)).map_err(plain) }
    library::make_home(&note(keep))?;
    fsutil::replace(&note(keep), &serde_json::to_vec(&all).map_err(|e| e.to_string())?).map_err(plain)
}
fn plain(e: io::Error) -> String { e.to_string() }
/// A name and not a path, whoever wrote it.
fn is_name(name: &str) -> bool { Path::new(name).file_name().is_some_and(|n| n == name) }

/// Copies the files with these names. What they replace goes into a new folder in `keep` first, and
/// if that fails the file stays as it is.
pub fn bring(shared: &Path, here: &Places, names: &[String], keep: &Path) -> Brought {
    let (mut out, mut time) = (Brought::default(), Time::default());
    let ready = turn(keep).and_then(|turn| set_aside(keep).map(|()| turn).map_err(plain));
    let _turn = match ready { Ok(t) => t, Err(why) => { out.failed = names.iter().map(|n| (n.clone(), why.clone())).collect(); return out } };
    for name in names {
        match bring_one(shared, here, name, keep, &mut time) { Ok(()) => out.count += 1, Err(why) => out.failed.push((name.clone(), why)) }
    }
    // Empty if nothing was replaced. One with something in it stays.
    if !time.kept.is_empty() { let emptied = keep.join(&time.kept); let _ = fs::remove_dir(&emptied); }
    out
}
fn bring_one(shared: &Path, here: &Places, name: &str, keep: &Path, time: &mut Time) -> Result<(), String> {
    if !is_name(name) { return Err(t("that isn't a file name").into()) }
    let own = here.of_file(name).ok_or(t("it is neither color settings nor a profile"))?;
    let new = wanted(&shared.join(name)).ok_or(t("it can't be read, or isn't what its name says"))?;
    if time.kept.is_empty() { time.kept = folder_for(keep, &times(keep)).map_err(plain)? }
    let replaced = fsutil::is_taken(&own);
    if replaced { fsutil::copy_new(&own, &keep.join(&time.kept).join(name)).map_err(plain)? }
    time.done.push(Wrote { name: name.into(), sum: crc32fast::hash(&new), replaced });
    // Written down before it happens, so that a crash in between can be undone too.
    let done = write_down(keep, time).and_then(|()| {
        if let Some(d) = own.parent() { fs::create_dir_all(d).map_err(plain)? }
        fsutil::replace(&own, &new).map_err(plain)
    });
    if done.is_err() { time.done.pop(); write_down(keep, time)? }
    done
}
/// A new folder, whose name no other time has either.
fn folder_for(keep: &Path, others: &[Time]) -> io::Result<String> {
    // First, because it closes the folder to others.
    library::make_home(&note(keep)).map_err(io::Error::other)?;
    let name = (1..).map(|n| fsutil::with_number("before", n)).find(|n| !fsutil::is_taken(&keep.join(n)) && !others.iter().any(|t| t.kept == *n)).unwrap_or_default();
    let new = keep.join(&name);
    fs::create_dir(&new)?;
    Ok(name)
}

/// Puts back what was there before the last time. A file that someone changed since then is left
/// alone and named. What was kept stays in `keep`.
pub fn take_back(here: &Places, keep: &Path) -> Back {
    let mut out = Back::default();
    if !can_undo(keep) { return out }
    let _turn = match turn(keep) { Ok(t) => t, Err(why) => { out.failed = times(keep).pop().into_iter().flat_map(|t| t.done).map(|w| (w.name, why.clone())).collect(); return out } };
    let Some(mut time) = times(keep).pop() else { return out };
    // A note that someone else wrote could name any folder.
    let kept = is_name(&time.kept).then(|| keep.join(&time.kept));
    time.done.retain(|w| match undo(w, here, kept.as_deref()) {
        Ok(true) => false,
        Ok(false) => { out.left.push(w.name.clone()); false }
        Err(why) => { out.failed.push((w.name.clone(), plain(why))); true }
    });
    // If this fails, it is only offered once more.
    let _ = write_down(keep, &time);
    out
}
/// False if the file has to stay as it is.
fn undo(w: &Wrote, here: &Places, kept: Option<&Path>) -> io::Result<bool> {
    let Some(own) = here.of_file(&w.name).filter(|_| is_name(&w.name)) else { return Ok(false) };
    let now = match files::read(&own, LARGEST) { Ok(b) => Some(b), Err(e) if e.kind() == io::ErrorKind::NotFound => None, Err(e) => return Err(e) };
    let is_ours = now.as_ref().is_some_and(|b| crc32fast::hash(b) == w.sum);
    if !w.replaced {
        if is_ours { fsutil::remove_if_there(&own)? }
        return Ok(is_ours || now.is_none())
    }
    // If the kept one is gone, the new one is better than none.
    let Some(old) = kept.and_then(|k| files::read(&k.join(&w.name), LARGEST).ok()) else { return Ok(false) };
    if now.as_ref() == Some(&old) { return Ok(true) }
    if is_ours { fsutil::replace(&own, &old)? }
    Ok(is_ours)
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
        assert_eq!(take_back(&s.here, &s.keep), Back::default());
        assert!(!can_undo(&s.keep), "only once");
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
        assert_eq!((take_back(&s.here, &s.keep), fs::read(&own).unwrap()), (Back::default(), b"old".to_vec()));
    }

    #[test]
    fn a_note_that_someone_changed_leads_nowhere_else() {
        let s = studio();
        let other = s._d.path().join("other.csf");
        fs::write(&other, "x").unwrap();
        fs::create_dir_all(&s.keep).unwrap();
        fs::create_dir_all(&s.here.settings).unwrap();
        let w = Wrote { name: "../../other.csf".into(), sum: crc32fast::hash(b"x"), replaced: false };
        fs::write(note(&s.keep), serde_json::to_vec(&[Time { done: vec![w], kept: "../..".into() }]).unwrap()).unwrap();
        take_back(&s.here, &s.keep);
        assert!(other.exists());
    }

    #[test]
    fn a_change_made_since_then_stays() {
        let s = studio();
        assert_eq!(bring(&s.shared, &s.here, &names(&["House.csf"]), &s.keep).count, 1);
        fs::write(s.here.settings.join("House.csf"), "someone's own").unwrap();
        assert_eq!(take_back(&s.here, &s.keep), Back { left: names(&["House.csf"]), ..Default::default() });
        assert_eq!(fs::read(s.here.settings.join("House.csf")).unwrap(), b"someone's own");
    }

    #[test]
    fn without_the_kept_one_the_new_one_stays() {
        let s = studio();
        fs::create_dir_all(&s.here.settings).unwrap();
        fs::write(s.here.settings.join("House.csf"), "old").unwrap();
        bring(&s.shared, &s.here, &names(&["House.csf"]), &s.keep);
        fs::remove_dir_all(s.keep.join("before")).unwrap();
        assert_eq!(take_back(&s.here, &s.keep), Back { left: names(&["House.csf"]), ..Default::default() });
        assert_eq!(fs::read(s.here.settings.join("House.csf")).unwrap(), b"new");
    }

    #[test]
    fn nothing_lands_anywhere_else() {
        let s = studio();
        fs::write(s._d.path().join("out.csf"), "x").unwrap();
        let b = bring(&s.shared, &s.here, &names(&["../out.csf", "notes.txt", "Fake.icc", "gone.csf", ""]), &s.keep);
        assert!(b.count == 0 && b.failed.len() == 5 && !can_undo(&s.keep) && !s.here.settings.exists() && !s.here.profiles.exists());
    }

    #[test]
    fn each_time_is_undone_by_itself() {
        let s = studio();
        fs::create_dir_all(&s.here.settings).unwrap();
        let own = s.here.settings.join("House.csf");
        fs::write(&own, "old").unwrap();
        let one = names(&["House.csf"]);
        bring(&s.shared, &s.here, &one, &s.keep);
        fs::write(s.shared.join("House.csf"), "newer").unwrap();
        bring(&s.shared, &s.here, &one, &s.keep);
        // One that fails doesn't count.
        assert_eq!(bring(&s.shared, &s.here, &names(&["gone.csf"]), &s.keep).failed.len(), 1);
        for was in [b"newer".to_vec(), b"new".to_vec()] {
            assert!(fs::read(&own).unwrap() == was && can_undo(&s.keep));
            assert_eq!(take_back(&s.here, &s.keep), Back::default());
        }
        assert!(fs::read(&own).unwrap() == b"old" && !can_undo(&s.keep));
    }

    #[cfg(unix)]
    #[test]
    fn what_fails_can_be_tried_again() {
        use std::os::unix::fs::PermissionsExt;
        let s = studio();
        fs::create_dir_all(&s.here.settings).unwrap();
        let own = s.here.settings.join("House.csf");
        fs::write(&own, "old").unwrap();
        let lock = |yes| fs::set_permissions(&s.here.settings, fs::Permissions::from_mode(if yes { 0o500 } else { 0o700 })).unwrap();
        lock(true);
        assert!(bring(&s.shared, &s.here, &names(&["House.csf"]), &s.keep).failed.len() == 1 && !can_undo(&s.keep), "there is nothing to undo");
        lock(false);
        bring(&s.shared, &s.here, &names(&["House.csf", "Press.icc"]), &s.keep);
        lock(true);
        let b = take_back(&s.here, &s.keep);
        lock(false);
        assert!(b.left.is_empty() && b.failed.len() == 1 && b.failed[0].0 == "House.csf" && can_undo(&s.keep) && !s.here.profiles.join("Press.icc").exists());
        assert!(take_back(&s.here, &s.keep) == Back::default() && fs::read(&own).unwrap() == b"old" && !can_undo(&s.keep));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_the_shared_folder_is_not_followed() {
        let s = studio();
        fs::write(s._d.path().join("private"), "x").unwrap();
        std::os::unix::fs::symlink(s._d.path().join("private"), s.shared.join("Link.csf")).unwrap();
        assert!(states(&s).contains(&("Link.csf".into(), State::Unusable)));
        assert!(bring(&s.shared, &s.here, &names(&["Link.csf"]), &s.keep).count == 0 && !s.here.settings.exists());
    }

    #[cfg(unix)]
    #[test]
    fn nobody_else_can_look_at_what_was_kept() {
        use std::os::unix::fs::PermissionsExt;
        let s = studio();
        assert!(bring(&s.shared, &s.here, &names(&["House.csf"]), &s.keep).count == 1);
        assert_eq!(s.keep.metadata().unwrap().permissions().mode() & 0o077, 0);
    }

    #[test]
    fn a_damaged_note_is_kept_and_a_new_one_begins() {
        let s = studio();
        fs::create_dir_all(&s.here.settings).unwrap();
        let own = s.here.settings.join("House.csf");
        fs::write(&own, "old").unwrap();
        fs::create_dir(&s.keep).unwrap();
        fs::write(note(&s.keep), "[{\"done\":").unwrap();
        assert!(!can_undo(&s.keep));
        assert_eq!(bring(&s.shared, &s.here, &names(&["House.csf"]), &s.keep).count, 1);
        assert_eq!(fs::read_to_string(s.keep.join("damaged.json")).unwrap(), "[{\"done\":");
        assert!(can_undo(&s.keep) && take_back(&s.here, &s.keep) == Back::default());
        assert_eq!(fs::read_to_string(own).unwrap(), "old");
    }

    #[test]
    fn two_windows_at_once_take_turns() {
        let s = studio();
        fs::create_dir_all(&s.here.settings).unwrap();
        let all: Vec<String> = (0..20).map(|n| format!("{n}.csf")).collect();
        for n in &all { for (d, b) in [(&s.shared, "new"), (&s.here.settings, "old")] { fs::write(d.join(n), b).unwrap() } }
        std::thread::scope(|t| for half in all.chunks(10) { let s = &s; t.spawn(move || assert_eq!(bring(&s.shared, &s.here, half, &s.keep), Brought { count: 10, failed: vec![] })); });
        for _ in 0..2 { assert_eq!(take_back(&s.here, &s.keep), Back::default()) }
        assert!(all.iter().all(|n| fs::read_to_string(s.here.settings.join(n)).unwrap() == "old"));
    }
}
