//! The way back from a rename that didn't come to its end, whether it was refused just now
//! or cut off last week. All of it is worked out first, from the notes and from what is on
//! the disk, and a person sees every change before it is made. Nothing here replaces a file.
use super::notes::{self, Busy, Look, Noted, Notes, Page};
use super::order::{self, Op};
use super::{check_name, is_sidecar, key, How, Move, Step};
use crate::entry::{ext_of, natural};
use crate::fsutil::{carried, copy_new, is_temporary, rename_new, unseen, with_number};
use crate::meta::sidecar;
use crate::{clock, disk as fs, files};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, SystemTime};

const IN_THE_WAY: &str = "an earlier rename in this folder was cut off. Open the folder in BridgeCraft and choose \"Put the old names back\" first";
const CHANGED: &str = "The folder changed meanwhile, so nothing was done. Look at the list again";
const GOING_ON: &str = "another rename is still going on in this folder";
impl From<Busy> for String { fn from(_: Busy) -> String { GOING_ON.into() } }

/// A rename that was cut off in a folder, and just what putting it back will do.
#[derive(Clone, Debug)]
pub struct CutOff {
    pub dir: PathBuf,
    /// Each file by its name now, with the name it will get. A copy of tags that the rename made gets none: it goes away.
    pub changes: Vec<(String, Option<String>)>,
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
    let noted: HashSet<&String> = all.iter().flat_map(|(_, p)| p.ops.iter().map(|op| &op.to)).collect();
    all.iter().find_map(|(path, page)| offer(&list, path, page)).or_else(|| hidden(&list, ours.iter().filter(|n| !noted.contains(n)).cloned().collect()))
}

/// Whether a rename would be refused because of an earlier one.
pub fn in_the_way(steps: &[Step], home: &Path) -> Result<(), String> {
    let dirs: BTreeSet<&Path> = steps.iter().filter_map(|s| s.from.parent()).collect();
    if dirs.into_iter().any(|d| cut_off(d, &[], home).is_some()) { Err(IN_THE_WAY.into()) } else { Ok(()) }
}

/// Makes the changes that were shown, if they are still right.
pub fn put_back(shown: &CutOff, home: &Path) -> Result<(), String> {
    let (dir, nothing) = (&shown.dir, |e: io::Error| format!("Nothing was done: {e}"));
    let turn = notes::turn(home)?;
    if cut_off(dir, &ours(dir), home).as_ref() != Some(shown) { return Err(CHANGED.into()) }
    let mut notes = match &shown.notes {
        Some(p) => { let mut n = Notes::hold(p)?.ok_or(CHANGED)?.0; n.add(&shown.page).map_err(nothing)?; n }
        None => Notes::start(home, dir, &shown.page).map_err(nothing)?,
    };
    drop(turn);
    let (page, done) = carry_out(dir, shown.page.clone(), &mut notes);
    settle(dir, &page, notes, home);
    done.map_err(|e| format!("Not all names are back yet: {e}. Open this folder again to see what is left"))
}

/// Leaves the names as they are now, and forgets the old ones.
pub fn keep(shown: &CutOff, home: &Path) -> Result<(), String> {
    let _turn = notes::turn(home)?;
    if !shown.can_keep || cut_off(&shown.dir, &ours(&shown.dir), home).as_ref() != Some(shown) { return Err(CHANGED.into()) }
    if let Some((n, _)) = shown.notes.as_deref().map(Notes::hold).transpose()?.flatten() { n.remove() }
    Ok(())
}

/// Notes for a rename that is about to begin, if no earlier one is in the way.
pub(super) fn begin(home: &Path, dir: &Path, page: &Page) -> Result<Notes, String> {
    let _turn = notes::turn(home)?;
    let list = Listing::of(dir).map_err(|e| e.to_string())?;
    for (path, page) in notes::all(home, dir)? {
        if offer(&list, &path, &page).is_some() { return Err(IN_THE_WAY.into()) }
        // It came to its end, and only the notes are left. Any others may be about another disk.
        if is_settled(&list, &page) { clear(dir, &page); let _ = fs::remove_file(&path); }
    }
    Notes::start(home, dir, page).map_err(|e| format!("couldn't note the old names first: {e}"))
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
    if !files.iter().any(|f| list.look(&f.now).is_some()) { return None }
    let page = plan(&list, files, refused).page;
    notes.add(&page).ok().map(|_| page)
}
/// How many parts were done, and why it stopped there.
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
        let to = crate::fsutil::name_of(Path::new(carried(&op.to).unwrap_or(&op.to)));
        if e.kind() != io::ErrorKind::AlreadyExists { return format!("{to}: {e}") }
        format!("{to} already exists{}", if is_sidecar(Path::new(&to)) { " with other tags" } else { "" })
    })
}

/// Removes the notes if every file was seen where it belongs. In doubt they stay. True if so.
pub(super) fn settle(dir: &Path, page: &Page, notes: Notes, home: &Path) -> bool {
    let is_done = Listing::of(dir).is_ok_and(|l| is_settled(&l, page));
    if is_done { clear(dir, page); if let Ok(_turn) = notes::turn(home) { notes.remove() } }
    is_done
}
fn is_settled(list: &Listing, page: &Page) -> bool {
    let end: Vec<Noted> = after(page, page.ops.len()).into_iter().filter(|f| !page.spare.contains(&f.now)).collect();
    if page.back { end.iter().all(|f| f.now == f.was) && is_in_place(list, &end) } else { is_in_place(list, &end) || is_in_place(list, &page.files) }
}
/// Whether each of these files is seen where it is thought to be. Tags may have changed since.
fn is_in_place(list: &Listing, files: &[Noted]) -> bool { files.iter().all(|f| list.look(&f.now).is_some_and(|l| is_side(f) || f.look.as_ref().is_none_or(|was| was.distance(&l) < 2))) }
/// How many of them can't be seen there. Nothing if the folder can't be read.
pub(super) fn misnamed(dir: &Path, files: &[Noted]) -> Option<usize> { Listing::of(dir).ok().map(|l| files.iter().filter(|f| !is_in_place(&l, std::slice::from_ref(f))).count()) }
fn clear(dir: &Path, page: &Page) { for p in page.spare.iter().map(|n| dir.join(n)) { let _ = fs::remove_file(&p); } }

/// The names in a folder, as they are written there.
pub(super) struct Listing { dir: PathBuf, names: HashSet<String>, loosely: HashSet<String> }
impl Listing {
    pub fn of(dir: &Path) -> io::Result<Listing> {
        let names = fs::read_dir(dir)?.map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned())).collect::<io::Result<HashSet<_>>>()?;
        // It had files a moment ago. This is what an unplugged disk leaves behind.
        if names.is_empty() { return Err(io::ErrorKind::NotFound.into()) }
        Ok(Listing { dir: dir.into(), loosely: names.iter().map(|n| name_key(n)).collect(), names })
    }
    /// Some disks write accents their own way, so what isn't listed at all is asked for.
    fn look(&self, name: &str) -> Option<Look> { if self.names.contains(name) || !self.loosely.contains(&name_key(name)) { Look::at(&self.dir.join(name)) } else { None } }
    fn has(&self, f: &Noted) -> bool { self.look(&f.now).is_some() }
    /// Whether it is the noted file that has this name now, and not one that got it since. A hidden name is given only once.
    fn is(&self, f: &Noted, name: &str) -> bool { self.look(name).is_some_and(|l| is_temporary(name) || f.look.as_ref().is_none_or(|was| was.distance(&l) < 2)) }
}

/// Where each file is after this many parts.
pub(super) fn after(page: &Page, parts: usize) -> Vec<Noted> {
    let mut files = page.files.clone();
    let mut at: HashMap<String, usize> = files.iter().enumerate().map(|(i, f)| (f.now.clone(), i)).collect();
    for op in &page.ops[..parts] {
        let Some(mut i) = at.get(&op.from).copied() else { continue };
        if op.copy { files.push(Noted { now: op.to.clone(), look: None, copy: true, ..files[i].clone() }); i = files.len() - 1 } else { at.remove(&op.from); files[i].now.clone_from(&op.to) }
        at.insert(op.to.clone(), i);
    }
    files
}

/// How many parts were done: the number after which the files would be just where they are.
/// Hidden names tell that best, then the size and dates behind the others. Files that
/// can't be told apart leave more than one answer, so this is the first and the last.
fn reached(list: &Listing, page: &Page) -> (usize, usize) {
    /// What should be behind a name: nothing, a copy, or this file.
    #[derive(Clone, Copy)]
    enum Behind<'a> { Nothing, Copy, File(&'a Look) }
    let mut behind: HashMap<&str, Behind> = page.ops.iter().flat_map(|op| [&*op.from, &op.to]).map(|n| (n, Behind::Nothing)).collect();
    for f in &page.files { behind.insert(&f.now, f.look.as_ref().map_or(Behind::Copy, Behind::File)); }
    let there: HashMap<&str, Look> = behind.keys().filter_map(|n| Some((*n, list.look(n)?))).collect();
    // How much is wrong with a name: first for hidden ones, then for others.
    let wrong = |name: &str, b: Behind| {
        let n = match (b, there.get(name)) { (Behind::Nothing, None) | (Behind::Copy, Some(_)) => 0, (Behind::File(a), Some(b)) => a.distance(b), _ => 2 };
        if is_temporary(name) { (n, 0) } else { (0, n) }
    };
    let mut sum = behind.iter().map(|(n, b)| wrong(n, *b)).fold((0_i64, 0_i64), |a, b| (a.0 + b.0, a.1 + b.1));
    let mut best = (sum, 0, 0);
    for (i, op) in page.ops.iter().enumerate() {
        let moved = behind.get(&*op.from).copied().unwrap_or(Behind::Nothing);
        for (name, new) in [(&*op.from, if op.copy { moved } else { Behind::Nothing }), (&*op.to, if op.copy { Behind::Copy } else { moved })] {
            let old = behind.insert(name, new).unwrap_or(Behind::Nothing);
            let (a, b) = (wrong(name, old), wrong(name, new));
            sum = (sum.0 + b.0 - a.0, sum.1 + b.1 - a.1);
        }
        if sum < best.0 { best = (sum, i + 1, i + 1) } else if sum == best.0 { best.2 = i + 1 }
    }
    (best.1, best.2)
}

/// What these notes have to offer, if their rename was cut off here.
fn offer(list: &Listing, path: &Path, page: &Page) -> Option<CutOff> {
    let (first, last) = reached(list, page);
    let mut files = after(page, first);
    // Tags may have changed since, so those of a photo that is here count too.
    let here: HashSet<String> = files.iter().filter(|f| !is_side(f) && list.is(f, &f.now)).map(group_of).collect();
    let is_ours = |f: &Noted, name: &str| list.is(f, name) || is_side(f) && here.contains(&group_of(f)) && list.look(name).is_some();
    let tied: HashSet<String> = files.iter().zip(after(page, last)).filter(|(a, b)| a.now != b.now && is_ours(a, &a.now) && is_ours(a, &b.now)).map(|(a, _)| a.was.clone()).collect();
    if tied.is_empty() && (last == page.ops.len() && !page.back || first == 0 && !page.back) { return None }
    files.retain(|f| !f.copy || list.has(f));
    let unclear: HashSet<String> = files.iter().filter(|f| tied.contains(&f.was)).map(group_of).collect();
    let mut found = plan(list, files, &tied);
    // What stays with them is done with as well, or it would be offered again on its own.
    found.page.files.retain(|f| is_temporary(&f.now) || !unclear.contains(&group_of(f)));
    found.notes = Some(path.into());
    // On the way back, a person already read which ones are parted.
    (!tied.is_empty() || !found.changes.is_empty() || !page.back && !found.parted.is_empty()).then_some(found)
}

fn name_key(name: &str) -> String { key(Path::new(name)) }
fn is_side(f: &Noted) -> bool { is_sidecar(Path::new(&f.was)) }
fn side_of(name: &str) -> String { sidecar(Path::new(name)).to_string_lossy().into_owned() }

/// The way back for these files, except those to leave alone. A photo and its tag file go
/// together. If something else has an old name now, they get a number after it.
fn plan(list: &Listing, mut files: Vec<Noted>, leave: &HashSet<String>) -> CutOff {
    new_sidecars(list, &mut files);
    let all = grouped(&files);
    let groups: Vec<Vec<usize>> = all.values().map(|g| going(list, &files, g, leave)).filter(|g| g.iter().any(|i| files[*i].copy || files[*i].now != files[*i].was)).collect();
    // Nothing is said about files that only have the names of noted ones.
    let ours: Vec<Vec<usize>> = all.values().filter(|g| g.iter().any(|i| list.is(&files[*i], &files[*i].now))).map(|g| g.iter().copied().filter(|i| list.has(&files[*i])).collect()).collect();
    let can_keep = ours.iter().all(|g| g.iter().all(|i| !is_temporary(&files[*i].now)) && apart(g.iter().map(|i| &*files[*i].now)).is_empty());

    let going: HashSet<usize> = groups.iter().flatten().copied().collect();
    let left = files.iter().enumerate().filter(|(i, f)| !going.contains(i) && !f.copy && (f.now != f.was || leave.contains(&f.was))).count();
    // The tag files of photos that stay, and the names that are right already, with the group of each.
    let stays = |i: &usize| !going.contains(i) && !is_side(&files[*i]) && list.has(&files[*i]);
    let mut tags_of: HashMap<String, HashSet<String>> = HashMap::new();
    for f in (0..files.len()).filter(stays).map(|i| &files[i]) { tags_of.entry(name_key(&side_of(&f.now))).or_default().insert(group_of(f)); }
    let right: HashMap<String, String> = files.iter().filter(|f| f.now == f.was).map(|f| (name_key(&f.now), group_of(f))).collect();
    let vacated: HashSet<String> = going.iter().map(|i| &files[*i]).filter(|f| f.copy || f.now != f.was).map(|f| name_key(&f.now)).collect();
    let mut taken: HashSet<String> = list.loosely.difference(&vacated).cloned().collect();
    let old: HashSet<String> = files.iter().map(|f| name_key(&f.was)).collect();
    let mut moves = vec![];
    for g in &groups {
        let group = group_of(&files[g[0]]);
        let is_free = |n: usize, name: &String| {
            let k = name_key(name);
            let is_theirs = tags_of.get(&k).is_some_and(|all| all.iter().any(|g| *g != group));
            !is_theirs && if n == 1 { !taken.contains(&k) || right.get(&k) == Some(&group) } else { !taken.contains(&k) && !old.contains(&k) }
        };
        let photo = g.iter().map(|i| &files[*i]).find(|f| !is_side(f)).map(|f| f.was.clone());
        let new_name = |f: &Noted, n: usize| match &photo { Some(p) if n > 1 && is_side(f) => side_of(&with_number(p, n)), _ => with_number(&f.was, n) };
        let fits = |n: &usize| g.iter().map(|i| new_name(&files[*i], *n)).chain(photo.iter().map(|p| side_of(&with_number(p, *n)))).all(|name| is_free(*n, &name));
        let n = (1..).find(fits).unwrap_or(1);
        // Of photos that shared one tag file, those in place stay, and one with a number takes the copy.
        let is_shared = n > 1 && g.iter().any(|i| files[*i].copy);
        let mut takes_copy = is_shared && g.iter().any(|i| is_side(&files[*i]) && !files[*i].copy && files[*i].now == files[*i].was);
        for i in g {
            let f = &mut files[*i];
            let to = new_name(f, n);
            if f.copy && !std::mem::take(&mut takes_copy) { moves.push((f.now.clone(), None)); continue }
            if is_shared && !f.copy && f.now == f.was { continue }
            f.copy = false;
            taken.insert(name_key(&to));
            if f.now != to { moves.push((f.now.clone(), Some(to.clone()))) }
            f.was = to;
        }
    }
    let at_end = |i: &usize| if going.contains(i) { &*files[*i].was } else { &*files[*i].now };
    let mut parted: Vec<String> = ours.iter().flat_map(|g| apart(g.iter().filter(|i| !files[**i].copy || !going.contains(i)).map(at_end))).collect();
    parted.sort_by(|a, b| natural(a, b));
    CutOff { left, parted, can_keep: can_keep || moves.is_empty(), ..written(&list.dir, files, moves) }
}

/// A list of changes, and the page that makes them.
fn written(dir: &Path, files: Vec<Noted>, moves: Vec<(String, Option<String>)>) -> CutOff {
    let all = moves.iter().map(|(a, b)| Move { from: dir.join(a), to: dir.join(b.as_ref().unwrap_or(a)), how: if b.is_some() { How::Move } else { How::Drop } }).collect();
    // Can't fail: all these names are text.
    let part = order::parts(all).unwrap_or_default().into_values().next().unwrap_or_default();
    let mut changes = moves;
    changes.sort_by(|a, b| natural(a.1.as_ref().unwrap_or(&a.0), b.1.as_ref().unwrap_or(&b.0)).then_with(|| a.cmp(b)));
    CutOff { dir: dir.into(), changes, left: 0, parted: vec![], can_keep: false, is_known: true, notes: None, page: Page { files, ops: part.ops, spare: part.spare, back: true } }
}

/// A photo that was tagged since may have a tag file that the notes don't know.
fn new_sidecars(list: &Listing, files: &mut Vec<Noted>) {
    let known: HashSet<String> = files.iter().flat_map(|f| [name_key(&f.now), name_key(&f.was)]).collect();
    let new: BTreeMap<String, Noted> = files.iter().filter(|f| !is_side(f) && f.was != f.now)
        .map(|f| Noted { was: side_of(&f.was), now: side_of(&f.now), look: list.look(&side_of(&f.now)), copy: false })
        .filter(|s| s.look.is_some() && !known.contains(&name_key(&s.now)) && !known.contains(&name_key(&s.was))).map(|s| (s.now.clone(), s)).collect();
    files.extend(new.into_values());
}

/// What belongs together, by its old name: a photo and its tag file, or the RAW photos of one shot and theirs.
fn group_of(f: &Noted) -> String { if is_side(f) { name_key(&f.was) } else { name_key(&side_of(&f.was)) } }
fn grouped(files: &[Noted]) -> BTreeMap<String, Vec<usize>> {
    let mut all: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, f) in files.iter().enumerate() { all.entry(group_of(f)).or_default().push(i) }
    all
}
/// The photos of a group that aren't beside its tags, if it has any.
fn apart<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let (sides, photos): (Vec<&str>, Vec<&str>) = names.partition(|n| is_sidecar(Path::new(carried(n).unwrap_or(n))));
    let sides: HashSet<String> = sides.into_iter().map(name_key).collect();
    photos.into_iter().filter(|p| !sides.is_empty() && !sides.contains(&name_key(&side_of(p)))).map(str::to_owned).collect()
}

/// What of a group goes back: files that are there and still the same ones. Tag files go
/// where their photo goes, whatever is in them now.
fn going(list: &Listing, files: &[Noted], g: &[usize], leave: &HashSet<String>) -> Vec<usize> {
    let all = || g.iter().map(|i| &files[*i]);
    // If a photo was replaced, going without it would part the others from their tags. A copy with other tags in it by now would lose them.
    let is_changed = |f: &Noted| if f.copy { !all().any(|o| is_side(o) && !o.copy && is_copy(&list.dir.join(&o.now), &list.dir.join(&f.now))) } else { !is_side(f) && list.has(f) && !list.is(f, &f.now) };
    let stays = all().any(|f| leave.contains(&f.was) || is_changed(f));
    let (has_photos, has_one_here) = (all().any(|f| !is_side(f)), all().any(|f| !is_side(f) && list.has(f)));
    g.iter().copied().filter(|i| {
        let f = &files[*i];
        // Nothing stays hidden.
        if is_temporary(&f.now) { return list.has(f) && !leave.contains(&f.was) && !(f.copy && is_changed(f)) }
        !stays && list.has(f) && if has_photos { has_one_here } else { list.is(f, &f.now) }
    }).collect()
}

/// Whether `new` is a copy of `old`, or as much of one as was made.
fn is_copy(old: &Path, new: &Path) -> bool {
    let read = |p| files::read(p, files::LARGEST);
    read(old).is_ok_and(|a| read(new).is_ok_and(|b| a.starts_with(&b)))
}

/// The names in a folder that BridgeCraft made.
fn ours(dir: &Path) -> Vec<String> { Listing::of(dir).map_or(vec![], |l| l.names.into_iter().filter(|n| is_temporary(n)).collect()) }

/// Hidden files without notes, say from another computer. Each gets the name it carries, with
/// a number if that is taken. They wait until nothing happened here for a while: it may be renaming.
fn hidden(list: &Listing, mut ours: Vec<String>) -> Option<CutOff> {
    ours.retain(|n| carried(n).is_some() && list.names.contains(n));
    if ours.is_empty() || !is_quiet(&list.dir, &ours) { return None }
    // Tag files come first, and never go to a photo that is there: it may have others.
    ours.sort_by_key(|n| (!is_sidecar(Path::new(carried(n).unwrap_or(n))), n.clone()));
    let tags: HashSet<String> = list.names.iter().map(|n| name_key(&side_of(n))).collect();
    let mut taken = list.loosely.clone();
    let mut last: HashMap<String, usize> = HashMap::new();
    let files: Vec<Noted> = ours.into_iter().map(|now| {
        let name = visible(carried(&now).unwrap_or(&now));
        let is_free = |n: &usize| {
            #[cfg(test)]
            super::tests::TRIES.set(super::tests::TRIES.get() + 1);
            let k = name_key(&with_number(&name, *n));
            !taken.contains(&k) && !tags.contains(&k)
        };
        let n = (last.get(&name_key(&name)).map_or(1, |n| n + 1)..).find(is_free).unwrap_or(1);
        last.insert(name_key(&name), n);
        let was = with_number(&name, n);
        taken.insert(name_key(&was));
        Noted { look: list.look(&now), was, now, copy: false }
    }).collect();
    let moves = files.iter().map(|f| (f.now.clone(), Some(f.was.clone()))).collect();
    Some(CutOff { is_known: false, ..written(&list.dir, files, moves) })
}

/// For this many seconds. Only tests change it.
#[doc(hidden)]
pub static QUIET: AtomicU64 = AtomicU64::new(600);

/// Whether nothing got another name here for ten minutes.
fn is_quiet(dir: &Path, names: &[String]) -> bool {
    let long = Duration::from_secs(QUIET.load(Relaxed));
    let is_old = |t: SystemTime| clock::now().duration_since(t).is_ok_and(|d| d >= long);
    fs::metadata(dir).and_then(|m| m.modified()).is_ok_and(is_old) && names.iter().all(|n| { let p = dir.join(n); fs::symlink_metadata(&p) }.is_ok_and(|m| changed(&m).is_none_or(is_old)))
}
/// When something about a file changed last, its name included. Windows doesn't say.
#[cfg(unix)]
fn changed(m: &fs::Metadata) -> Option<SystemTime> { Some(SystemTime::UNIX_EPOCH + Duration::from_secs(std::os::unix::fs::MetadataExt::ctime(m).try_into().ok()?)) }
#[cfg(not(unix))]
fn changed(_: &fs::Metadata) -> Option<SystemTime> { None }

/// The name that a hidden file carries. It comes from the folder, so it may be no name to use, or not show what it is.
fn visible(name: &str) -> String {
    if check_name(name).is_ok() && !name.contains(unseen) { return name.into() }
    let ending = ext_of(Path::new(name));
    let is_plain = !ending.is_empty() && ending.len() <= 8 && ending.bytes().all(|b| b.is_ascii_alphanumeric());
    if is_plain { format!("Found file.{ending}") } else { "Found file".into() }
}
