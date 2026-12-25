//! A rename writes down what it is about to do, in a hidden file beside the photos, and
//! ticks off each part. If the program or the computer stops halfway, that file is still
//! there, and with it the old names can be put back. Nothing here ever replaces a file.
use super::order::Op;
use crate::disk::{self as fs, File, OpenOptions, TryLockError};
use crate::entry::ext_of;
use crate::{background, files};
use crate::fsutil::{carried, copy_new, free_name, is_taken, is_temporary, rename_new, temp_beside, NOTES, UNFINISHED_NOTES};
use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const LARGEST: u64 = 64 * 1024 * 1024;
const LOOKS: usize = 10;
const MOMENT: Duration = Duration::from_millis(20);

/// The notes of a rename. While it goes on they are locked, which ends with the program.
pub(super) struct Notes { path: PathBuf, file: File }

/// The notes belong to a rename that is still going on.
struct Busy;

impl Notes {
    /// On the disk for good before the first name changes.
    pub fn start(dir: &Path, ops: &[Op]) -> io::Result<Notes> {
        let path = temp_beside(&dir.join(NOTES)).with_extension(&NOTES[1..]);
        let tmp = path.with_extension(&UNFINISHED_NOTES[1..]);
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        // Some network disks have no locks. The notes still help there.
        let _ = file.try_lock();
        // Under their own name only when they are whole and locked.
        let ready = serde_json::to_vec(ops).map_err(io::Error::from)
            .and_then(|mut b| { b.push(b'\n'); file.write_all(&b) }).and_then(|_| file.sync_all()).and_then(|_| rename_new(&tmp, &path));
        if let Err(e) = ready { let _ = fs::remove_file(&tmp); return Err(e) }
        Ok(Notes { path, file })
    }

    fn resume(path: &Path) -> Result<Option<(Notes, Vec<u8>)>, Busy> {
        if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= LARGEST) { return Ok(None) }
        let Ok(mut file) = OpenOptions::new().read(true).append(true).open(path) else { return Ok(None) };
        // Another window may be looking at them for a moment, as opposed to renaming.
        let is_held = |_: &usize| matches!(file.try_lock(), Err(TryLockError::WouldBlock)) && { background::pause(MOMENT); true };
        if (0..LOOKS).take_while(is_held).count() == LOOKS { return Err(Busy) }
        let mut text = vec![];
        if file.read_to_end(&mut text).is_err() { return Ok(None) }
        Ok(Some((Notes { path: path.into(), file }, text)))
    }

    /// Ticks off one part after it is done, or takes back a tick before that part is. Without it, the names on the disk still tell.
    pub fn tick(&mut self, done: bool) { let _ = self.file.write_all(if done { b"+" } else { b"-" }); }
    pub fn remove(self) { let _ = fs::remove_file(&self.path); }
}

pub(super) fn carry_out(dir: &Path, op: &Op) -> io::Result<()> {
    let (from, to) = (dir.join(&op.from), dir.join(&op.to));
    if op.copy { copy_new(&from, &to) } else { rename_new(&from, &to) }
}

/// What couldn't be put back.
#[derive(Debug, Default)]
pub struct Left { /** Under another name, since something else has the old one. */ pub renamed: usize, /** Still to do. */ pub stuck: usize, why: String }

impl Left {
    /// Empty if all is as it was.
    pub fn text(&self) -> String {
        let files = |n: usize| if n == 1 { "1 file".into() } else { format!("{n} files") };
        let renamed = (self.renamed > 0).then(|| format!("{} couldn't have the old name back, because something else has it now", files(self.renamed)));
        let stuck = (self.stuck > 0).then(|| format!("not all old names are back yet ({}). Open this folder again to put them back", self.why));
        [renamed, stuck].into_iter().flatten().collect::<Vec<_>>().join("; ")
    }
    pub(super) fn add(&mut self, other: Left) {
        self.renamed += other.renamed;
        self.stuck += other.stuck;
        if self.why.is_empty() { self.why = other.why }
    }
}

/// Goes back through what was done, last part first. It stops where the disk doesn't let
/// it go on; the notes then stay, for the next try.
pub(super) fn take_back(dir: &Path, done: &[Op], mut notes: Option<Notes>) -> Left {
    let mut left = Left::default();
    for (i, op) in done.iter().enumerate().rev() {
        if let Some(n) = &mut notes { n.tick(false) }
        match take_back_one(dir, op) {
            Ok(as_it_was) => left.renamed += usize::from(!as_it_was),
            Err(e) => { (left.stuck, left.why) = (i + 1, e.to_string()); return left }
        }
    }
    if let Some(n) = notes { n.remove() }
    left
}

/// Whether the file has its old name again. One that is gone needs none.
fn take_back_one(dir: &Path, op: &Op) -> io::Result<bool> {
    let (old, new) = (dir.join(&op.from), dir.join(&op.to));
    if !is_taken(&new) { return Ok(true) }
    if op.copy && is_copy(&old, &new)? { return fs::remove_file(&new).map(|_| true) }
    match rename_new(&new, &old) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            // Something else took the old name. A hidden file still has to come back.
            if is_temporary(&op.to) { rename_new(&new, &free_name(dir, op.from.as_ref()))? }
            Ok(false)
        }
        done => done.map(|_| true),
    }
}

/// Whether `new` is a copy of `old`, or as much of one as was made.
fn is_copy(old: &Path, new: &Path) -> io::Result<bool> {
    Ok(is_taken(old) && files::read(old, files::LARGEST)?.starts_with(&files::read(new, files::LARGEST)?))
}

/// A rename that was cut off in a folder.
#[derive(Clone, Debug, PartialEq)]
pub struct CutOff { pub dir: PathBuf, /** What each file is called now, and what it was called. */ pub names: Vec<(String, String)> }

/// The parts that were done, and their notes if there are any.
pub(super) struct Found { done: Vec<Op>, notes: Option<Notes> }

/// Looks for a rename that was cut off. `ours` are the names in the folder that BridgeCraft made.
pub fn cut_off(dir: &Path, ours: &[String]) -> Option<CutOff> {
    find(dir, ours).map(|f| CutOff { dir: dir.into(), names: names(&f.done) })
}

/// Puts the old names back. Looks again first, since the folder may have changed.
pub fn put_back(dir: &Path) -> Left {
    find(dir, &ours(dir)).map_or_else(Left::default, |f| take_back(dir, &f.done, f.notes))
}

/// The names in a folder that BridgeCraft made.
pub(super) fn ours(dir: &Path) -> Vec<String> {
    fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| is_temporary(n)).collect()
}

pub(super) fn find(dir: &Path, ours: &[String]) -> Option<Found> {
    // Those of a rename that never began. One about to begin has them locked, or is refused if they are gone.
    for name in ours.iter().filter(|n| n.ends_with(UNFINISHED_NOTES)) { if let Some((notes, _)) = Notes::resume(&dir.join(name)).ok()? { notes.remove() } }
    for name in ours.iter().filter(|n| n.ends_with(NOTES)) {
        let Some((notes, text)) = Notes::resume(&dir.join(name)).ok()? else { continue };
        let Some((mut done, ticks)) = read(&text) else { continue };
        done.truncate(reached(&done, ticks, |n| is_taken(&dir.join(n))));
        if !done.is_empty() { return Some(Found { done, notes: Some(notes) }) }
        // It had not begun, or everything is back.
        notes.remove();
    }
    // Without notes, a file still carries its old name.
    let done: Vec<Op> = ours.iter().filter(|n| is_taken(&dir.join(n))).filter_map(|n| Some(Op { copy: false, from: carried(n)?.into(), to: n.clone() })).collect();
    (!done.is_empty()).then_some(Found { done, notes: None })
}

/// The parts of a rename, and how many were ticked off. The file may be damaged, or
/// not from BridgeCraft at all, so nothing is taken from it that a rename wouldn't do.
fn read(text: &[u8]) -> Option<(Vec<Op>, usize)> {
    let end = text.iter().position(|b| *b == b'\n')?;
    let ops: Vec<Op> = serde_json::from_slice(&text[..end]).ok()?;
    let count = |tick| text[end..].iter().filter(|b| **b == tick).count();
    are_ours(&ops).then(|| (ops, count(b'+').saturating_sub(count(b'-'))))
}

/// Only names in this folder, each file keeps its ending, and a hidden one was put there by an earlier part.
fn are_ours(ops: &[Op]) -> bool {
    let is_name = |n: &str| Path::new(n).file_name().is_some_and(|f| f == n) && !(cfg!(windows) && n.contains(':'));
    let ending = |n: &str| ext_of(Path::new(carried(n).unwrap_or(n)));
    let mut hidden = HashSet::new();
    ops.iter().all(|op| {
        let known = !is_temporary(&op.from) || hidden.contains(&op.from);
        if is_temporary(&op.to) { hidden.insert(&op.to); }
        known && is_name(&op.from) && is_name(&op.to) && ending(&op.from) == ending(&op.to) && (!op.copy || carried(&op.to).is_some())
    })
}

/// How many parts were done. Hidden names on the disk tell that best, then the others,
/// which someone may have used since. The ticks are one behind at most, or more after a
/// power cut, so they only decide between equals.
fn reached(ops: &[Op], ticks: usize, is_there: impl Fn(&str) -> bool) -> usize {
    let mut expected: HashMap<&str, (bool, bool)> = HashMap::new();
    for op in ops { for (name, first) in [(&op.from, true), (&op.to, false)] { expected.entry(name).or_insert_with(|| (first, is_there(name))); } }
    let mut wrong = (0, 0);
    for (name, (first, there)) in &expected { *tally(&mut wrong, name) += i64::from(first != there) }
    let distance = |i: usize| (2 * i).abs_diff(2 * ticks + 1);
    let mut best = (wrong, distance(0), 0);
    for (i, op) in ops.iter().enumerate() {
        for (name, now) in [(&op.from, op.copy), (&op.to, true)] {
            let Some((before, there)) = expected.get_mut(name.as_str()) else { continue };
            *tally(&mut wrong, name) += i64::from(now != *there) - i64::from(before != there);
            *before = now;
        }
        best = best.min((wrong, distance(i + 1), i + 1));
    }
    best.2
}
fn tally<'a>((hidden, others): &'a mut (i64, i64), name: &str) -> &'a mut i64 { if is_temporary(name) { hidden } else { others } }

/// What each file is called after these parts, and what it was called before them.
/// Sidecars are left out: they go with their files.
fn names(done: &[Op]) -> Vec<(String, String)> {
    let mut was: HashMap<&str, &str> = HashMap::new();
    for op in done.iter().filter(|op| !op.copy) {
        let first = was.remove(&*op.from).unwrap_or(&op.from);
        was.insert(&op.to, first);
    }
    let mut all: Vec<_> = was.into_iter().filter(|(now, first)| now != first && ext_of(Path::new(first)) != "xmp").map(|(now, first)| (now.to_owned(), first.to_owned())).collect();
    all.sort_by(|a, b| crate::entry::natural(&a.1, &b.1));
    all
}
