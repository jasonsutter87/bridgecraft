//! The way back from a rename that didn't come to its end, whether it was refused just now
//! or cut off last week.
//!
//! The rules:
//! - All of it is worked out first, from the notes and from what is on the disk, and a person
//!   sees every change before it is made. Then it is worked out again, and if anything is
//!   different by now, nothing is done.
//! - Nothing here replaces a file. If something else has an old name now, the file that had
//!   it gets a number after it.
//! - Only files that are still the noted ones go back. Those that were replaced, or can't be
//!   told from each other, keep the names they have, and the person hears how many they are.
//! - A photo and its tag file go together, whatever is in the tag file by now. Where that
//!   can't be, the person hears which photos won't be beside their tags.
//! - Nothing stays hidden for long: a hidden file gets its name back even if the photos that
//!   it belongs to keep theirs.
//! - The notes stay until every file that goes back was seen in its place. Those that are gone,
//!   or keep the names they have, are done with once a person said "Put back".
//! - What is hidden and has no way back in the notes is shown again like one without notes.
//!
//! `seen` finds out how far the rename came, `plan_back` which file gets which name, and
//! `order` in what order. This file carries it out. Hidden files without notes are for `hidden`.
use crate::words::t;
use crate::tr;
use super::notes::{self, Busy, Noted, Notes, Page};
use super::order::Op;
use super::plan_back::{offer, plan};
use super::seen::{after, is_in_place, Listing};
use super::{hidden, is_sidecar, Step};
use crate::disk as fs;
use crate::fsutil::{carried, copy_new, is_temporary, name_of, rename_new};
use std::collections::{BTreeSet, HashSet};
use std::io;
use std::path::{Path, PathBuf};

fn unfinished() -> &'static str { t("an earlier rename in this folder was cut off. Open the folder in BridgeCraft and choose \"Put the old names back\" first") }
fn changed() -> &'static str { t("The folder changed meanwhile, so nothing was done. Look at the list again") }
fn going_on() -> &'static str { t("another rename is still going on in this folder") }
impl From<Busy> for String { fn from(_: Busy) -> String { going_on().into() } }

/// A file by its name now, with the name it will get. A copy of tags that the rename made gets none: it goes away.
pub(super) type Change = (String, Option<String>);

/// A rename that was cut off in a folder, and just what putting it back will do.
#[derive(Clone, Debug)]
pub struct CutOff {
    pub dir: PathBuf,
    pub changes: Vec<Change>,
    /// Files that keep the names they have: moved or replaced since, or not to be told from another one.
    pub left: usize,
    /// Photos that won't be beside their tag file, by the name they will have.
    pub parted: Vec<String>,
    /// Whether the names can stay: no file is hidden, and none is apart from its tags.
    pub can_keep: bool,
    /// Whether there are notes. If not, hidden files only get a name that can be seen.
    pub is_known: bool,
    pub(super) notes: Option<PathBuf>,
    pub(super) page: Page,
}
/// Two are the same if a person would see the same.
impl PartialEq for CutOff { fn eq(&self, o: &CutOff) -> bool { (&self.dir, &self.changes, self.left, &self.parted, self.can_keep, &self.notes) == (&o.dir, &o.changes, o.left, &o.parted, o.can_keep, &o.notes) } }

/// Looks for a rename that was cut off, and changes nothing. `ours` are the names in the folder that BridgeCraft made.
pub fn cut_off(dir: &Path, ours: &[String], home: &Path) -> Option<CutOff> {
    let all = notes::all(home, dir).ok()?;
    if all.is_empty() && ours.is_empty() { return None }
    let list = Listing::of(dir).ok()?;
    if let Some(found) = all.iter().find_map(|(path, page)| offer(&list, path, page)) { return Some(found) }
    // The next rename removes what one that came to its end has left to delete.
    let spare: HashSet<&String> = all.iter().filter(|(_, p)| !p.spare.is_empty() && is_settled(&list, p)).flat_map(|(_, p)| &p.spare).collect();
    hidden::found(&list, ours.iter().filter(|n| !spare.contains(n)).cloned().collect())
}

/// Whether a rename would be refused because of an earlier one.
pub fn in_the_way(steps: &[Step], home: &Path) -> Result<(), String> {
    let dirs: BTreeSet<&Path> = steps.iter().filter_map(|s| s.from.parent()).collect();
    if dirs.into_iter().any(|d| cut_off(d, &[], home).is_some()) { Err(unfinished().into()) } else { Ok(()) }
}

/// Whether a person who looks now would see the same as they did.
fn is_still_right(shown: &CutOff, home: &Path) -> bool {
    let ours: Vec<String> = Listing::of(&shown.dir).map_or(vec![], |l| l.names.into_iter().filter(|n| is_temporary(n)).collect());
    cut_off(&shown.dir, &ours, home).as_ref() == Some(shown)
}

/// Makes the changes that were shown, if they are still right.
pub fn put_back(shown: &CutOff, home: &Path) -> Result<(), String> {
    let (dir, nothing) = (&shown.dir, |e: io::Error| tr!("Nothing was done: {why}", why = e));
    let turn = notes::turn(home)?;
    if !is_still_right(shown, home) { return Err(changed().into()) }
    let mut notes = match &shown.notes {
        Some(p) => { let mut n = Notes::hold(p)?.ok_or(changed())?.0; n.add(&shown.page).map_err(nothing)?; n }
        None => Notes::start(home, dir, &shown.page).map_err(nothing)?,
    };
    drop(turn);
    let (page, done) = carry_out(dir, shown.page.clone(), &mut notes);
    settle(dir, &page, notes, home);
    done.map_err(|e| tr!("Not all names are back yet: {why}. Open this folder again to see what is left", why = e))
}

/// Leaves the names as they are now, and forgets the old ones.
pub fn keep(shown: &CutOff, home: &Path) -> Result<(), String> {
    let _turn = notes::turn(home)?;
    if !shown.can_keep || !is_still_right(shown, home) { return Err(changed().into()) }
    if let Some((n, _)) = shown.notes.as_deref().map(Notes::hold).transpose()?.flatten() { n.remove() }
    Ok(())
}

/// Notes for a rename that is about to begin, if no earlier one is in the way.
pub(super) fn begin(home: &Path, dir: &Path, page: &Page) -> Result<Notes, String> {
    let _turn = notes::turn(home)?;
    let list = Listing::of(dir).map_err(|e| e.to_string())?;
    for (path, page) in notes::all(home, dir)? {
        if offer(&list, &path, &page).is_some() { return Err(unfinished().into()) }
        // It came to its end, and only the notes are left. Any others may be about another disk.
        if is_settled(&list, &page) { clear(dir, &page); let _ = fs::remove_file(&path); }
    }
    Notes::start(home, dir, page).map_err(|e| tr!("couldn't note the old names first: {why}", why = e))
}

/// Does what is on a page. If the disk refuses something, it goes back as far as it can
/// and says why. The page it ended with is in the notes, so they always know how far it came.
pub(super) fn carry_out(dir: &Path, mut page: Page, notes: &mut Notes) -> (Page, Result<(), String>) {
    /// A disk that refuses this many refuses all.
    const REFUSALS: usize = 5;
    let (mut refused, mut first) = (HashSet::new(), Ok(()));
    for _ in 0..REFUSALS {
        let Err((done, why)) = run(dir, &page) else { break };
        first = first.and(Err(why));
        let files = after(&page, done);
        // What was refused on the way back is left alone, and the others go on.
        if page.back { refused.extend(files.iter().find(|f| f.now == page.ops[done].from).map(|f| f.was.clone())); }
        let Some(p) = way_back(dir, files, &refused, notes) else { break };
        page = p;
    }
    (page, first)
}
/// Notes the way back for these files. Nothing if the notes can't be written, or none of the
/// files can be seen: then the disk is gone, and the notes stay just as they are.
pub(super) fn way_back(dir: &Path, files: Vec<Noted>, refused: &HashSet<String>, notes: &mut Notes) -> Option<Page> {
    let list = Listing::of(dir).ok()?;
    if !files.iter().any(|f| list.has(f)) { return None }
    let page = plan(&list, files, refused).page;
    notes.add(&page).ok().map(|_| page)
}
/// If it stops, how many parts were done, and why.
fn run(dir: &Path, page: &Page) -> Result<(), (usize, String)> {
    page.ops.iter().enumerate().try_for_each(|(i, op)| {
        #[cfg(test)]
        super::tests::MEANWHILE.with_borrow_mut(|f| f(op));
        one(dir, op).map_err(|e| (i, e))
    })
}

pub(super) fn one(dir: &Path, op: &Op) -> Result<(), String> {
    let (from, to) = (dir.join(&op.from), dir.join(&op.to));
    let done = if op.copy { copy_new(&from, &to) } else { rename_new(&from, &to) };
    done.map_err(|e| {
        let to = name_of(Path::new(carried(&op.to).unwrap_or(&op.to)));
        if e.kind() != io::ErrorKind::AlreadyExists { return format!("{to}: {e}") }
        if is_sidecar(Path::new(&to)) { tr!("{name} already exists with other tags", name = to) } else { tr!("{name} already exists", name = to) }
    })
}

/// Removes the notes if every file was seen where it belongs. In doubt they stay.
pub(super) fn settle(dir: &Path, page: &Page, notes: Notes, home: &Path) {
    if !Listing::of(dir).is_ok_and(|l| is_settled(&l, page)) { return }
    clear(dir, page);
    if let Ok(_turn) = notes::turn(home) { notes.remove() }
}
/// A rename may have come to its end, or be back at its start. A way back only has an end.
fn is_settled(list: &Listing, page: &Page) -> bool {
    let end: Vec<Noted> = after(page, page.ops.len()).into_iter().filter(|f| !page.spare.contains(&f.now)).collect();
    if page.back { end.iter().all(|f| f.now == f.was) && is_in_place(list, &end) } else { is_in_place(list, &end) || is_in_place(list, &page.files) }
}
fn clear(dir: &Path, page: &Page) { for p in page.spare.iter().map(|n| dir.join(n)) { let _ = fs::remove_file(&p); } }
