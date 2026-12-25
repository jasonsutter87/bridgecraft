//! Before a rename begins, BridgeCraft writes down what it is about to do, and then ticks
//! off each part. If the program or the computer stops halfway, that is still there, and
//! with it the old names can be put back. The notes are in BridgeCraft's own folder and
//! not beside the photos, so a folder that comes from someone else never brings any.
use super::order::Op;
use crate::disk::{self as fs, File, OpenOptions, TryLockError};
use crate::{attributes, background, library};
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Room for about a million files.
const LARGEST: u64 = 256 * 1024 * 1024;
const LOOKS: usize = 10;
const MOMENT: Duration = Duration::from_millis(20);

/// What tells a file from another one that has its name later.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Look { size: u64, modified: Option<i64>, created: Option<i64> }

impl Look {
    pub fn at(path: &Path) -> Option<Look> {
        let m = fs::symlink_metadata(path).ok()?;
        // Windows hands this date on to the next file that gets the name, so it says nothing there.
        let created = nanos(m.created()).filter(|_| cfg!(not(windows)));
        Some(Look { size: m.len(), modified: nanos(m.modified()), created })
    }
    /// A photo that was tagged since still has the day it was made.
    pub fn is_same(&self, now: &Look) -> bool { self == now || self.created.is_some() && self.created == now.created }
}
fn nanos(t: io::Result<SystemTime>) -> Option<i64> { t.ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos().try_into().ok() }

/// A file of a rename. A tag file that the rename copied has the old name of the first one, and no look.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Noted { pub was: String, pub now: String, pub look: Option<Look>, pub copy: bool }

/// Everything a rename is about to do in one folder.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Page { pub files: Vec<Noted>, pub ops: Vec<Op>, pub spare: Vec<String> }

/// While a rename goes on, its notes are locked, which ends with the program.
pub(super) struct Notes { path: PathBuf, file: File }

/// The notes belong to a rename that is still going on.
pub(super) struct Busy;

/// The notes of a folder. Another disk can turn up under the same path, so its date counts too.
fn place(home: &Path, dir: &Path) -> PathBuf {
    let real = fs::canonicalize(dir).unwrap_or_else(|_| dir.into());
    let made = fs::metadata(dir).ok().and_then(|m| nanos(m.created())).unwrap_or_default();
    // FNV-1a: short, and the same in every version of BridgeCraft.
    let hash = real.as_os_str().as_encoded_bytes().iter().chain(&made.to_le_bytes()).fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3));
    home.join("renames").join(format!("{hash:016x}"))
}

/// Notes are made and removed by one copy of BridgeCraft at a time.
pub(super) fn turn(home: &Path) -> Result<Option<File>, String> {
    // Both folders, so that both are closed to others.
    library::make_home(&home.join("renames"))?;
    library::turn(&home.join("renames/notes"), library::PATIENCE)
}

impl Notes {
    /// On the disk for good before the first name changes. The caller has the turn.
    pub fn start(home: &Path, dir: &Path, page: &Page) -> io::Result<Notes> {
        let path = place(home, dir);
        let mut how = OpenOptions::new();
        attributes::for_us_only(how.read(true).append(true).create_new(true));
        let mut notes = Notes { file: how.open(&path)?, path };
        // Some network disks have no locks. The notes still help there.
        let _ = notes.file.try_lock();
        if let Err(e) = notes.add(page) { let _ = fs::remove_file(&notes.path); return Err(e) }
        Ok(notes)
    }

    /// Takes over the notes of a folder, and what they say, unless a rename is going on there.
    pub fn hold(home: &Path, dir: &Path) -> Result<Option<(Notes, Vec<u8>)>, Busy> {
        let path = place(home, dir);
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= LARGEST) { return Ok(None) }
        let Ok(mut file) = OpenOptions::new().read(true).append(true).open(&path) else { return Ok(None) };
        // Another window may be looking at them for a moment, as opposed to renaming.
        let is_held = |_: &usize| matches!(file.try_lock(), Err(TryLockError::WouldBlock)) && { background::pause(MOMENT); true };
        if (0..LOOKS).take_while(is_held).count() == LOOKS { return Err(Busy) }
        let mut text = vec![];
        if file.read_to_end(&mut text).is_err() { return Err(Busy) }
        Ok(Some((Notes { path, file }, text)))
    }
    /// Only what they say, and nothing if there are none.
    pub fn look(home: &Path, dir: &Path) -> Result<Vec<u8>, Busy> { Notes::hold(home, dir).map(|n| n.map_or(vec![], |n| n.1)) }

    /// From here on, only this page counts.
    pub fn add(&mut self, page: &Page) -> io::Result<()> {
        let text = [b"\n", &serde_json::to_vec(page)?[..], b"\n"].concat();
        self.file.write_all(&text)?;
        self.file.sync_all()
    }
    /// Ticks off a part. Without the tick, the files on the disk still tell.
    pub fn tick(&mut self) { let _ = self.file.write_all(b"+"); }
    /// Nothing is left to put back, whoever still reads these notes.
    pub fn end(&mut self) { let _ = self.file.write_all(b"=").and_then(|_| self.file.sync_all()); }
    /// The caller has the turn.
    pub fn remove(self) { let _ = fs::remove_file(&self.path); }
}

/// The page that counts, how many parts were ticked off, and whether it came to an end.
pub(super) fn read(text: &[u8]) -> Option<(Page, usize, bool)> {
    let lines: Vec<&[u8]> = text.split(|b| *b == b'\n').collect();
    // A page that was being added may have no end. Then the one before it counts.
    lines.windows(2).rev().find_map(|l| Some((serde_json::from_slice(l[0]).ok()?, l[1].iter().filter(|b| **b == b'+').count(), l[1].contains(&b'='))))
}
