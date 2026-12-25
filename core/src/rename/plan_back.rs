//! Which file gets which name on the way back. Nothing is changed here: this only makes the
//! list that a person sees, and the page that does the same. back.rs has the rules.
use super::back::{Change, CutOff};
use super::notes::{Noted, Page};
use super::seen::{after, is_side, name_key, reached, side_of, Listing};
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

/// The way back for these files, except those to leave alone. A photo and its tag file go
/// together. If something else has an old name now, they get a number after it.
pub(super) fn plan(list: &Listing, mut files: Vec<Noted>, leave: &HashSet<String>) -> CutOff {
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
pub(super) fn written(dir: &Path, files: Vec<Noted>, moves: Vec<Change>) -> CutOff {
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
