//! Which file gets which name on the way back. Nothing is changed here: this only makes the
//! list that a person sees, and the page that does the same. back.rs has the rules.
//!
//! What belongs together is one group, and each group is decided as a whole: first who of it
//! goes back, and then the number that all of its names get, if one of them is taken.
use super::back::{Change, CutOff};
use super::notes::{Noted, Page};
use super::seen::{after, is_in_place, is_side, name_key, reached, side_of, Listing};
use super::{is_sidecar, order, How, Move};
use crate::entry::natural;
use crate::files;
use crate::fsutil::{carried, is_temporary, with_number};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

/// What these notes have to offer, if their rename was cut off here.
pub(super) fn offer(list: &Listing, path: &Path, page: &Page) -> Option<CutOff> {
    let (first, last) = reached(list, page);
    let mut files = after(page, first);
    // Tags may have changed since, so those of a photo that is here count too.
    let here: HashSet<String> = files.iter().filter(|f| !is_side(f) && list.is(f, &f.now)).map(group_of).collect();
    let is_ours = |f: &Noted, name: &str| list.is(f, name) || is_side(f) && here.contains(&group_of(f)) && list.look(name).is_some();
    // Files that could be the one or the other, by their old names. They are left alone.
    let tied: HashSet<String> = files.iter().zip(after(page, last)).filter(|(a, b)| a.now != b.now && is_ours(a, &a.now) && is_ours(a, &b.now)).map(|(a, _)| a.was.clone()).collect();
    // It never began, or it came to its end.
    let is_whole = !page.back && (first == 0 || last == page.ops.len());
    if tied.is_empty() && is_whole { return None }
    files.retain(|f| !f.copy || list.has(f));
    let unclear: HashSet<String> = files.iter().filter(|f| tied.contains(&f.was)).map(group_of).collect();
    let mut found = plan(list, files, &tied);
    // What stays with them is done with as well, or it would be offered again on its own.
    // So are files that are gone, were replaced or keep another name: nobody will see them in their old places.
    let moving: HashSet<&String> = found.changes.iter().map(|c| &c.0).collect();
    found.page.files.retain(|f| moving.contains(&f.now) || f.now == f.was && !unclear.contains(&group_of(f)) && is_in_place(list, std::slice::from_ref(f)));
    found.notes = Some(path.into());
    // On the way back, a person already read which ones are parted.
    (!tied.is_empty() || !found.changes.is_empty() || !page.back && !found.parted.is_empty()).then_some(found)
}

/// The way back for these files, except those to leave alone, which are given by their old names.
pub(super) fn plan(list: &Listing, mut files: Vec<Noted>, leave: &HashSet<String>) -> CutOff {
    new_sidecars(list, &mut files);
    let groups = groups(list, &files, leave);
    let is_fine_now = |g: &Group| g.here.iter().all(|i| !is_temporary(&files[*i].now)) && apart(g.here.iter().map(|i| &*files[*i].now)).is_empty();
    let can_keep = groups.iter().all(is_fine_now);
    let going: HashSet<usize> = groups.iter().flat_map(|g| &g.going).copied().collect();
    let left = files.iter().enumerate().filter(|(i, f)| !going.contains(i) && !f.copy && (f.now != f.was || leave.contains(&f.was))).count();

    let mut names = Names::of(list, &files, &going);
    let mut changes = vec![];
    for g in groups.iter().filter(|g| !g.going.is_empty()) { changes.extend(g.go_back(&mut files, &mut names)) }

    let at_end = |i: &usize| if going.contains(i) { &*files[*i].was } else { &*files[*i].now };
    let mut parted: Vec<String> = groups.iter().flat_map(|g| apart(g.here.iter().filter(|i| !files[**i].copy || !going.contains(i)).map(at_end))).collect();
    parted.sort_by(|a, b| natural(a, b));
    CutOff { left, parted, can_keep: can_keep || changes.is_empty(), ..written(&list.dir, files, changes) }
}

/// A list of changes, and the page that makes them.
pub(super) fn written(dir: &Path, files: Vec<Noted>, mut changes: Vec<Change>) -> CutOff {
    let moves = changes.iter().map(|(a, b)| Move { from: dir.join(a), to: dir.join(b.as_ref().unwrap_or(a)), how: if b.is_some() { How::Move } else { How::Drop } }).collect();
    // Can't fail: all these names are text.
    let part = order::parts(moves).unwrap_or_default().into_values().next().unwrap_or_default();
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

/// What belongs together: a photo and its tag file, or the RAW photos of one shot and theirs.
/// The files are given by their places in the list of all of them.
struct Group {
    /// The old name of the tag file, whether there is one or not.
    key: String,
    /// Those that go back. None if all of these have their old names already.
    going: Vec<usize>,
    /// Those that are in the folder. None if they only have the names of noted ones: nothing is said about those.
    here: Vec<usize>,
}

fn group_of(f: &Noted) -> String { if is_side(f) { name_key(&f.was) } else { name_key(&side_of(&f.was)) } }

fn groups(list: &Listing, files: &[Noted], leave: &HashSet<String>) -> Vec<Group> {
    let mut all: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, f) in files.iter().enumerate() { all.entry(group_of(f)).or_default().push(i) }
    all.into_iter().map(|(key, group)| {
        let mut going = going(list, files, &group, leave);
        if going.iter().all(|i| !files[*i].copy && files[*i].now == files[*i].was) { going.clear() }
        let is_ours = group.iter().any(|i| list.is(&files[*i], &files[*i].now));
        Group { key, going, here: group.into_iter().filter(|i| is_ours && list.has(&files[*i])).collect() }
    }).collect()
}

/// What of a group goes back: files that are there and still the same ones. Tag files go
/// where their photo goes, whatever is in them now.
fn going(list: &Listing, files: &[Noted], group: &[usize], leave: &HashSet<String>) -> Vec<usize> {
    let all = || group.iter().map(|i| &files[*i]);
    // If a photo was replaced, going without it would part the others from their tags. A copy with other tags in it by now would lose them.
    let is_changed = |f: &Noted| if f.copy { !all().any(|o| is_side(o) && !o.copy && is_copy(&list.dir.join(&o.now), &list.dir.join(&f.now))) } else { !is_side(f) && list.has(f) && !list.is(f, &f.now) };
    let stays = all().any(|f| leave.contains(&f.was) || is_changed(f));
    let (has_photos, has_one_here) = (all().any(|f| !is_side(f)), all().any(|f| !is_side(f) && list.has(f)));
    group.iter().copied().filter(|i| {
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

/// The photos of a group that aren't beside its tags, if it has any.
fn apart<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let (sides, photos): (Vec<&str>, Vec<&str>) = names.partition(|n| is_sidecar(Path::new(carried(n).unwrap_or(n))));
    let sides: HashSet<String> = sides.into_iter().map(name_key).collect();
    photos.into_iter().filter(|p| !sides.is_empty() && !sides.contains(&name_key(&side_of(p)))).map(str::to_owned).collect()
}

impl Group {
    /// Gives all that go back their old names, or if one of those is taken, the same number after each.
    fn go_back(&self, files: &mut [Noted], names: &mut Names) -> Vec<Change> {
        let photo = self.going.iter().map(|i| &files[*i]).find(|f| !is_side(f)).map(|f| f.was.clone());
        // The tags of `a 2.png` are in `a 2.png.xmp`, and not in `a.png 2.xmp`.
        let new_name = |f: &Noted, n: usize| match &photo { Some(p) if n > 1 && is_side(f) => side_of(&with_number(p, n)), _ => with_number(&f.was, n) };
        // A tag file that is there would become this photo's, so that name has to be free as well.
        let fits = |n: &usize| self.going.iter().map(|i| new_name(&files[*i], *n)).chain(photo.iter().map(|p| side_of(&with_number(p, *n)))).all(|name| names.is_free(&name, *n, &self.key));
        let n = (1..).find(fits).unwrap_or(1);
        // Of photos that shared one tag file, those in place stay, and one with a number takes the copy.
        let is_shared = n > 1 && self.going.iter().any(|i| files[*i].copy);
        let mut takes_copy = is_shared && self.going.iter().any(|i| is_side(&files[*i]) && !files[*i].copy && files[*i].now == files[*i].was);
        let mut changes = vec![];
        for i in &self.going {
            let f = &mut files[*i];
            let to = new_name(f, n);
            if f.copy && !std::mem::take(&mut takes_copy) { changes.push((f.now.clone(), None)); continue }
            if is_shared && !f.copy && f.now == f.was { continue }
            f.copy = false;
            names.taken.insert(name_key(&to));
            if f.now != to { changes.push((f.now.clone(), Some(to.clone()))) }
            f.was = to;
        }
        changes
    }
}

/// What decides whether a file that goes back can have a name. All of them are `name_key`s.
struct Names {
    /// What is in the folder, without the names that are left behind, and with those given out since.
    taken: HashSet<String>,
    /// Every old name. No other file gets one of these by its number.
    old: HashSet<String>,
    /// The names that are right already. Their own files are the only ones that ask for them without a number.
    right: HashSet<String>,
    /// The tag files that photos which stay would use, with the groups of those photos.
    tags_of: HashMap<String, HashSet<String>>,
}

impl Names {
    fn of(list: &Listing, files: &[Noted], going: &HashSet<usize>) -> Names {
        let stays = |(i, f): &(usize, &Noted)| !going.contains(i) && !is_side(f) && list.has(f);
        let mut tags_of: HashMap<String, HashSet<String>> = HashMap::new();
        for (_, f) in files.iter().enumerate().filter(stays) { tags_of.entry(name_key(&side_of(&f.now))).or_default().insert(group_of(f)); }
        let vacated: HashSet<String> = going.iter().map(|i| &files[*i]).filter(|f| f.copy || f.now != f.was).map(|f| name_key(&f.now)).collect();
        Names {
            taken: list.loosely.difference(&vacated).cloned().collect(),
            old: files.iter().map(|f| name_key(&f.was)).collect(),
            right: files.iter().filter(|f| f.now == f.was).map(|f| name_key(&f.now)).collect(),
            tags_of,
        }
    }

    /// Whether a file of this group can have this name, which has the number `n`.
    fn is_free(&self, name: &str, n: usize, group: &str) -> bool {
        let k = name_key(name);
        // Tags must not go to a photo that has others.
        if self.tags_of.get(&k).is_some_and(|all| all.iter().any(|g| g != group)) { return false }
        let is_open = !self.taken.contains(&k);
        if n == 1 { is_open || self.right.contains(&k) } else { is_open && !self.old.contains(&k) }
    }
}
