//! Before a rename begins, BridgeCraft writes down what it is about to do. If the program or
//! the computer stops halfway, that is still there, and with it the old names can be put
//! back. The notes are in BridgeCraft's own folder and not beside the photos, so a folder
//! that comes from someone else never brings any. They are only removed once every file
//! was seen in its place.
use super::order::Op;
use crate::disk::{self as fs, File, OpenOptions, TryLockError};
use crate::{attributes, background, library};
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Room for about a million files.
const LARGEST: u64 = 256 * 1024 * 1024;

/// What tells a file from another one that has its name later. Not every disk or system knows all of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Look { size: u64, modified: Option<i64>, created: Option<i64>, /** Its number on the disk. */ id: Option<u64> }

impl Look {
    pub fn at(path: &Path) -> Option<Look> {
        let m = fs::symlink_metadata(path).ok()?;
        // Windows hands this date on to the next file that gets the name, so it says nothing there.
        let created = nanos(m.created()).filter(|_| cfg!(not(windows)));
        #[cfg(not(target_arch = "wasm32"))]
        let id = attributes::number_of(path, &m);
        #[cfg(target_arch = "wasm32")]
        let id = None;
        Some(Look { size: m.len(), modified: nanos(m.modified()), created, id })
    }
    /// From here on it is another file.
    pub const ANOTHER: i64 = 2;
    /// How far apart they are: 0 is the same, 1 the same but for something small, and 2 another file.
    /// One with something else in it still has the day it was made, and one from a backup its size and date.
    pub fn distance(&self, now: &Look) -> i64 {
        fn may_be<T: PartialEq>(a: &Option<T>, b: &Option<T>) -> bool { a.is_none() || b.is_none() || a == b }
        let is_alike = (self.size, self.modified) == (now.size, now.modified);
        if is_alike && may_be(&self.created, &now.created) && may_be(&self.id, &now.id) { 0 } else if is_alike || self.created.is_some() && self.created == now.created { 1 } else { Look::ANOTHER }
    }
}
/// Some disks have no date for everything, and say 0.
fn nanos(t: io::Result<SystemTime>) -> Option<i64> { t.ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos().try_into().ok().filter(|n| *n > 0) }

/// A file of a rename. A tag file that the rename copied has the old name of the first one, and no look.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Noted { pub was: String, pub now: String, pub look: Option<Look>, pub copy: bool }
impl Noted {
    /// Whether a file that looks like this now can be the noted one. Nothing speaks against a copy.
    pub fn can_be(&self, now: &Look) -> bool { self.look.as_ref().is_none_or(|was| was.distance(now) < Look::ANOTHER) }
}

/// Everything that is about to be done in one folder: a rename, or the way back from one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Page { pub files: Vec<Noted>, pub ops: Vec<Op>, /** To delete once all is in place. */ pub spare: Vec<String>, pub back: bool }

impl Page {
    /// Nothing but names, so nothing outside the folder.
    fn is_sound(&self) -> bool {
        let is_name = |n: &String| Path::new(n).file_name().is_some_and(|f| f == &**n);
        self.files.iter().flat_map(|f| [&f.was, &f.now]).chain(self.ops.iter().flat_map(|o| [&o.from, &o.to])).chain(&self.spare).all(is_name)
    }
}

/// While a rename goes on, its notes are locked, which ends with the program.
pub(super) struct Notes { path: PathBuf, file: File }

/// The notes belong to a rename that is still going on.
pub(super) struct Busy;

/// What the notes of a folder are called: after its path, and after the folder itself, which may be moved.
/// Either can lead to notes about another one, so only the files in it tell. A number follows.
fn names(dir: &Path) -> [String; 2] {
    // FNV-1a: short, and the same in every version of BridgeCraft.
    let short = |bytes: &[u8]| format!("{:016x}", bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)));
    let real = fs::canonicalize(dir).unwrap_or_else(|_| dir.into());
    let path = short(real.as_os_str().as_encoded_bytes());
    let itself = Look::at(&real).and_then(|l| Some([l.id?.to_le_bytes(), nanos(fs::metadata(&real).ok()?.created())?.to_le_bytes()].concat()));
    [itself.map_or_else(|| path.clone(), |b| short(&b)), path]
}

/// Notes are made and removed by one copy of BridgeCraft at a time.
pub(super) fn turn(home: &Path) -> Result<Option<File>, String> {
    // Both folders, so that both are closed to others.
    library::make_home(&home.join("renames"))?;
    library::turn(&home.join("renames/notes"), library::PATIENCE)
}

/// Every page about this folder. Damaged ones say nothing, and stay.
pub(super) fn all(home: &Path, dir: &Path) -> Result<Vec<(PathBuf, Page)>, Busy> {
    let names = names(dir);
    let mut paths: Vec<PathBuf> = { let p = home.join("renames"); fs::read_dir(&p) }.into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().split('-').any(|part| names.iter().any(|n| n == part)))).collect();
    paths.sort();
    paths.into_iter().filter_map(|p| Notes::hold(&p).map(|n| n.map(|n| (p, n.1))).transpose()).collect()
}

impl Notes {
    /// On the disk for good before the first name changes. The caller has the turn.
    pub fn start(home: &Path, dir: &Path, page: &Page) -> io::Result<Notes> {
        let mut how = OpenOptions::new();
        attributes::for_us_only(how.read(true).append(true).create_new(true));
        let mut tries = (0..).map(|n| home.join("renames").join(format!("{}-{n}", names(dir).join("-")))).map(|path| how.open(&path).map(|file| Notes { path, file }));
        let mut notes = tries.find(|n| !n.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::AlreadyExists)).ok_or(io::ErrorKind::AlreadyExists)??;
        // Some network disks have no locks. The notes still help there.
        let _ = notes.file.try_lock();
        if let Err(e) = notes.add(page) { notes.remove(); return Err(e) }
        Ok(notes)
    }

    /// Takes over these notes, and what they say, unless a rename is going on.
    pub fn hold(path: &Path) -> Result<Option<(Notes, Page)>, Busy> {
        const LOOKS: usize = 10;
        const MOMENT: Duration = Duration::from_millis(20);
        if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= LARGEST) { return Ok(None) }
        let Ok(mut file) = OpenOptions::new().read(true).append(true).open(path) else { return Ok(None) };
        // Another window may be looking at them for a moment, as opposed to renaming.
        let is_held = |_: &usize| matches!(file.try_lock(), Err(TryLockError::WouldBlock)) && { background::pause(MOMENT); true };
        if (0..LOOKS).take_while(is_held).count() == LOOKS { return Err(Busy) }
        let mut text = vec![];
        if file.read_to_end(&mut text).is_err() { return Err(Busy) }
        // The last page counts. One that was being added may have no end, and then it is the one before.
        let page = text.split_inclusive(|b| *b == b'\n').rev().filter(|l| l.ends_with(b"\n")).find_map(|l| serde_json::from_slice::<Page>(l).ok());
        Ok(page.filter(Page::is_sound).map(|p| (Notes { path: path.into(), file }, p)))
    }

    /// From here on, only this page counts.
    pub fn add(&mut self, page: &Page) -> io::Result<()> {
        self.file.write_all(&[b"\n", &serde_json::to_vec(page)?[..], b"\n"].concat())?;
        self.file.sync_all()
    }
    pub fn remove(self) { let _ = fs::remove_file(&self.path); }
}
