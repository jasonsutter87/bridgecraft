//! Puts the old names back after a rename that was cut off or refused. All of it is worked
//! out first, from the notes and from what is on the disk now, so that a person can see
//! every change before it is made. Nothing here ever replaces a file.
use super::notes::{self, Look, Noted, Notes, Page};
use super::order::{self, Op};
use super::{check_name, is_sidecar, key, How, Move, Step};
use crate::entry::{ext_of, natural};
use crate::fsutil::{carried, copy_new, is_taken, is_temporary, rename_new, unseen, with_number};
use crate::meta::sidecar;
use crate::{disk as fs, files};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

const IN_THE_WAY: &str = "an earlier rename in this folder was cut off. Open the folder in BridgeCraft and choose \"Put the old names back\" first";
const GOING_ON: &str = "another rename is still going on in this folder";

/// A rename that was cut off in a folder.
#[derive(Clone, Debug, PartialEq)]
pub struct CutOff {
    pub dir: PathBuf,
    /// Each file by its name now, with the name it will get. A copy that the rename made gets none: it goes away.
    pub changes: Vec<(String, Option<String>)>,
    /// Files that keep their new name, since something else has the old one.
    pub staying: usize,
    /// Whether it is known what the rename was about. If not, hidden files only get a name that can be seen.
    pub is_known: bool,
}

/// Looks for a rename that was cut off, and changes nothing. `ours` are the names in the folder that BridgeCraft made.
pub fn cut_off(dir: &Path, ours: &[String], home: &Path) -> Option<CutOff> {
    let text = Notes::look(home, dir).ok()?;
    let plan = find(dir, &text, ours);
    // It may have come to its end meanwhile, or another one may have begun.
    if Notes::look(home, dir).ok()? != text { return None }
    let found = plan.shown(dir);
    (!found.changes.is_empty()).then_some(found)
}

/// Whether a rename would be refused because of an earlier one.
pub fn in_the_way(steps: &[Step], home: &Path) -> Result<(), String> {
    let dirs: BTreeSet<&Path> = steps.iter().filter_map(|s| s.from.parent()).collect();
    if dirs.into_iter().any(|d| cut_off(d, &[], home).is_some()) { Err(IN_THE_WAY.into()) } else { Ok(()) }
}

/// Makes the changes that were shown, if they are still right.
pub fn put_back(shown: &CutOff, home: &Path) -> Result<(), String> {
    let dir = &shown.dir;
    let turn = notes::turn(home)?;
    let held = Notes::hold(home, dir).map_err(|_| GOING_ON)?;
    drop(turn);
    let (mut notes, text) = held.map_or((None, vec![]), |(n, t)| (Some(n), t));
    let spare = spare(&text);
    let hidden: Vec<String> = ours(dir).into_iter().filter(|n| !spare.contains(n)).collect();
    let plan = find(dir, &text, &hidden);
    if plan.shown(dir) != *shown { return Err("the folder changed meanwhile, so nothing was done. Look at the list again".into()) }
    let left = restore(dir, plan.files, &hidden, &mut notes);
    if left.is_all() { end(notes, dir, &spare, home) }
    let said = left.text();
    if said.is_empty() { Ok(()) } else { Err(said) }
}

/// Leaves the names as they are now. Files that are still hidden can be shown again afterwards.
pub fn keep(dir: &Path, home: &Path) -> Result<(), String> {
    let _turn = notes::turn(home)?;
    if let Some((n, _)) = Notes::hold(home, dir).map_err(|_| GOING_ON)? { n.remove() }
    Ok(())
}

/// Notes for a rename that is about to begin, once those of an earlier one are out of the way.
pub(super) fn begin(home: &Path, dir: &Path, page: &Page) -> Result<Option<Notes>, String> {
    let _turn = notes::turn(home)?;
    if let Some((old, text)) = Notes::hold(home, dir).map_err(|_| GOING_ON)? {
        if !find(dir, &text, &[]).is_empty() { return Err(IN_THE_WAY.into()) }
        remove_all(dir, &spare(&text));
        old.remove();
    }
    // A single change happens or it doesn't.
    if page.ops.len() < 2 { return Ok(None) }
    Notes::start(home, dir, page).map(Some).map_err(|e| format!("couldn't note the old names first: {e}"))
}
/// Nothing is left to put back. The spare files were kept until now in case there would be.
pub(super) fn end(notes: Option<Notes>, dir: &Path, spare: &[String], home: &Path) {
    let mut notes = notes;
    if let Some(n) = &mut notes { n.end() }
    remove_all(dir, spare);
    // If it isn't our turn, the next rename removes them.
    if let (Some(n), Ok(_turn)) = (notes, notes::turn(home)) { n.remove() }
}
/// What a rename that came to its end had yet to throw away.
fn spare(text: &[u8]) -> Vec<String> { notes::read(text).filter(|n| n.2).map_or(vec![], |n| n.0.spare) }
fn remove_all(dir: &Path, names: &[String]) { for p in names.iter().map(|n| dir.join(n)) { let _ = fs::remove_file(&p); } }

/// The names in a folder that BridgeCraft made.
fn ours(dir: &Path) -> Vec<String> {
    fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| is_temporary(n)).collect()
}

pub(super) fn carry_out(dir: &Path, op: &Op) -> io::Result<()> {
    let (from, to) = (dir.join(&op.from), dir.join(&op.to));
    if op.copy { copy_new(&from, &to) } else { rename_new(&from, &to) }
}

/// What couldn't be put back.
#[derive(Debug, Default)]
pub(super) struct Left { /** Something else has the old name. */ other: usize, /** Still to do. */ stuck: usize, why: String }

impl Left {
    /// Empty if all is as it was.
    pub fn text(&self) -> String {
        let files = |n: usize| if n == 1 { "1 file".into() } else { format!("{n} files") };
        let other = (self.other > 0).then(|| format!("{} couldn't have the old name back, because something else has it now", files(self.other)));
        let stuck = (self.stuck > 0).then(|| format!("not all old names are back yet ({}). Open this folder again to put them back", self.why));
        [other, stuck].into_iter().flatten().collect::<Vec<_>>().join("; ")
    }
    pub fn is_all(&self) -> bool { self.stuck == 0 }
    pub fn add(&mut self, new: Left) {
        self.other += new.other;
        self.stuck += new.stuck;
        if self.why.is_empty() { self.why = new.why }
    }
}

/// Goes back as far as it can. What the disk refuses stays as it is, and the others go on.
pub(super) fn restore(dir: &Path, mut files: Vec<Noted>, hidden: &[String], notes: &mut Option<Notes>) -> Left {
    /// A disk that refuses this many refuses all.
    const REFUSALS: usize = 5;
    let (mut stuck, mut why) = (HashSet::new(), String::new());
    while stuck.len() < REFUSALS {
        let plan = work_out(dir, files, hidden, &stuck);
        let other = plan.staying + plan.numbered;
        let Err(e) = plan.carry_out(dir, notes) else { return Left { other, stuck: stuck.len(), why } };
        if why.is_empty() { why = e.why }
        // Can't be: a file that was refused is left alone after that.
        if !stuck.insert(e.was) { break }
        files = e.files;
    }
    Left { other: 0, stuck: stuck.len(), why }
}

/// What the notes and the disk say together.
pub(super) fn find(dir: &Path, text: &[u8], ours: &[String]) -> Plan {
    let files = notes::read(text).filter(|n| !n.2).map_or(vec![], |(page, ticks, _)| after(&page, reached(dir, &page, ticks)));
    let spare = spare(text);
    let hidden: Vec<String> = ours.iter().filter(|n| !spare.contains(n)).cloned().collect();
    work_out(dir, files, &hidden, &HashSet::new())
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

/// How many parts were done: the number after which the files would be just where they
/// are. Hidden names tell that best, then the size and dates behind the others, which
/// someone may have used since. The ticks can be behind after a power cut, so they
/// only decide between equals.
fn reached(dir: &Path, page: &Page, ticks: usize) -> usize {
    /// What should be behind a name: nothing, a copy, or this file.
    #[derive(Clone, Copy)]
    enum Behind<'a> { Nothing, Copy, File(&'a Look) }
    let mut behind: HashMap<&str, Behind> = page.ops.iter().flat_map(|op| [&*op.from, &op.to]).map(|n| (n, Behind::Nothing)).collect();
    for f in &page.files { behind.insert(&f.now, f.look.as_ref().map_or(Behind::Copy, Behind::File)); }
    let there: HashMap<&str, Look> = behind.keys().filter_map(|n| Some((*n, Look::at(&dir.join(n))?))).collect();
    // How much is wrong with a name: first for hidden ones, then for others.
    let wrong = |name: &str, b: Behind| {
        let is_right = match (b, there.get(name)) { (Behind::Nothing, None) | (Behind::Copy, Some(_)) => true, (Behind::File(a), Some(b)) => a == b, _ => false };
        if is_right { (0, 0) } else if is_temporary(name) { (1, 0) } else { (0, 1) }
    };
    let mut sum = behind.iter().map(|(n, b)| wrong(n, *b)).fold((0_i64, 0_i64), |a, b| (a.0 + b.0, a.1 + b.1));
    let distance = |i: usize| (2 * i).abs_diff(2 * ticks + 1);
    let mut best = (sum, distance(0), 0);
    for (i, op) in page.ops.iter().enumerate() {
        let moved = behind.get(&*op.from).copied().unwrap_or(Behind::Nothing);
        for (name, new) in [(&*op.from, if op.copy { moved } else { Behind::Nothing }), (&*op.to, if op.copy { Behind::Copy } else { moved })] {
            let old = behind.insert(name, new).unwrap_or(Behind::Nothing);
            let (a, b) = (wrong(name, old), wrong(name, new));
            sum = (sum.0 + b.0 - a.0, sum.1 + b.1 - a.1);
        }
        best = best.min((sum, distance(i + 1), i + 1));
    }
    best.2
}

/// All that is to be done in a folder.
#[derive(Default)]
pub(super) struct Plan { files: Vec<Noted>, /** From one name to another. */ moves: Vec<(String, String)>, /** To throw away. */ copies: Vec<String>, staying: usize, numbered: usize, /** Whether the notes had a part in it. */ is_known: bool }

/// Why it stopped, which file that was about, and where all of them are.
pub(super) struct Refused { why: String, was: String, files: Vec<Noted> }

impl Plan {
    fn is_empty(&self) -> bool { self.moves.is_empty() && self.copies.is_empty() }

    fn shown(&self, dir: &Path) -> CutOff {
        let mut changes: Vec<_> = self.copies.iter().map(|c| (c.clone(), None)).chain(self.moves.iter().map(|(a, b)| (a.clone(), Some(b.clone())))).collect();
        changes.sort_by(|a, b| natural(a.1.as_ref().unwrap_or(&a.0), b.1.as_ref().unwrap_or(&b.0)).then_with(|| a.cmp(b)));
        CutOff { dir: dir.into(), changes, staying: self.staying, is_known: self.is_known }
    }

    /// Throws away the copies, and notes the moves that are about to be made.
    pub fn page(mut self, dir: &Path, notes: Option<&mut Notes>) -> Result<Page, Refused> {
        for c in &self.copies {
            let Some(i) = self.files.iter().position(|f| f.now == *c) else { continue };
            let copy = dir.join(c);
            if let Err(e) = fs::remove_file(&copy) { return Err(Refused { why: e.to_string(), was: self.files[i].was.clone(), files: self.files }) }
            self.files.swap_remove(i);
        }
        let moves = self.moves.iter().map(|(a, b)| Move { from: dir.join(a), to: dir.join(b), how: How::Move }).collect();
        // Can't fail: all these names are text.
        let ops = order::parts(moves).unwrap_or_default().into_values().next().unwrap_or_default().ops;
        let page = Page { files: self.files, ops, spare: vec![] };
        // Without this page, the one before still tells most of it.
        if let Some(n) = notes { let _ = n.add(&page); }
        Ok(page)
    }

    fn carry_out(self, dir: &Path, notes: &mut Option<Notes>) -> Result<(), Refused> {
        let page = self.page(dir, notes.as_mut())?;
        for (i, op) in page.ops.iter().enumerate() {
            if let Err(e) = carry_out(dir, op) {
                let files = after(&page, i);
                let was = files.iter().find(|f| f.now == op.from).map_or(op.from.clone(), |f| f.was.clone());
                return Err(Refused { why: e.to_string(), was, files });
            }
            if let Some(n) = notes { n.tick() }
        }
        Ok(())
    }
}

/// Files that stay together: a photo and its tag file, or the RAW photos of one shot and theirs.
type Group = Vec<Noted>;

fn name_key(name: &str) -> String { key(Path::new(name)) }
fn is_side(f: &Noted) -> bool { is_sidecar(Path::new(&f.was)) }
fn side_of(name: &str) -> String { sidecar(Path::new(name)).to_string_lossy().into_owned() }

fn work_out(dir: &Path, mut files: Vec<Noted>, hidden: &[String], stuck: &HashSet<String>) -> Plan {
    let there = |n: &str| is_taken(&dir.join(n));
    new_sidecars(&mut files, there);
    let (groups, mut lost) = groups(dir, &files);
    let is_blocked = blocked(&groups, stuck, there);
    let mut plan = Plan::default();
    for (g, _) in groups.iter().zip(&is_blocked).filter(|g| !g.1) {
        for f in g { if f.copy { plan.copies.push(f.now.clone()) } else if f.was != f.now { plan.moves.push((f.now.clone(), f.was.clone())) } }
    }
    let mut given: HashSet<String> = plan.moves.iter().map(|m| name_key(&m.1)).collect();
    let is_free = |given: &HashSet<String>, n: &str| !there(n) && !given.contains(&name_key(n));
    for (g, _) in groups.iter().zip(&is_blocked).filter(|g| *g.1) {
        let photos = g.iter().filter(|f| !is_side(f) && f.was != f.now).count();
        if g.iter().any(|f| stuck.contains(&f.was)) { continue }
        if !g.iter().any(|f| is_temporary(&f.now)) && !is_apart(g) { plan.staying += photos; continue }
        // A hidden file has to be seen again, and a photo keeps its tags, if not under the old name.
        plan.numbered += photos.max(1);
        plan.copies.extend(g.iter().filter(|f| f.copy && is_temporary(&f.now)).map(|f| f.now.clone()));
        let Some(names) = (2..).map(|n| numbered(g, n)).find(|names| names.iter().all(|n| is_free(&given, &n.1))) else { continue };
        given.extend(names.iter().map(|n| name_key(&n.1)));
        plan.moves.extend(names);
    }
    plan.is_known = !plan.is_empty() || !lost.is_empty();
    // Without notes, a file still carries its old name.
    let known: HashSet<&str> = files.iter().map(|f| &*f.now).collect();
    lost.extend(hidden.iter().filter(|n| !known.contains(&***n) && there(n)).cloned());
    lost.sort();
    for now in lost {
        let Some(name) = carried(&now).map(visible) else { continue };
        let Some(was) = (1..).map(|n| with_number(&name, n)).find(|n| is_free(&given, n)) else { continue };
        given.insert(name_key(&was));
        plan.moves.push((now.clone(), was.clone()));
        files.retain(|f| f.now != now);
        files.push(Noted { was, now, look: None, copy: false });
    }
    plan.files = files;
    plan
}

/// A photo that was tagged since may have a tag file that the notes don't know.
fn new_sidecars(files: &mut Vec<Noted>, there: impl Fn(&str) -> bool) {
    let known: HashSet<String> = files.iter().flat_map(|f| [name_key(&f.now), name_key(&f.was)]).collect();
    let new: BTreeMap<String, Noted> = files.iter().filter(|f| !is_side(f) && f.was != f.now && !is_temporary(&f.now))
        .map(|f| Noted { was: side_of(&f.was), now: side_of(&f.now), look: None, copy: false })
        .filter(|s| !known.contains(&name_key(&s.now)) && !known.contains(&name_key(&s.was)) && there(&s.now)).map(|s| (s.now.clone(), s)).collect();
    files.extend(new.into_values());
}

/// The files that are still there and still the same ones. Tag files go where their photo
/// goes, whatever is in them now. The second part are hidden copies that differ from the first one.
fn groups(dir: &Path, files: &[Noted]) -> (Vec<Group>, Vec<String>) {
    let mut all: BTreeMap<String, Group> = BTreeMap::new();
    let mut lost = vec![];
    let first: HashMap<&str, &str> = files.iter().filter(|f| !f.copy).map(|f| (&*f.was, &*f.now)).collect();
    for f in files {
        let Some(look) = Look::at(&dir.join(&f.now)) else { continue };
        let is_same = is_temporary(&f.now) || is_side(f) || f.look.as_ref().is_some_and(|l| l.is_same(&look));
        if !is_same { continue }
        if f.copy && !first.get(&*f.was).is_some_and(|a| is_copy(&dir.join(a), &dir.join(&f.now))) {
            if is_temporary(&f.now) { lost.push(f.now.clone()) }
            continue;
        }
        all.entry(if is_side(f) { name_key(&f.was) } else { name_key(&side_of(&f.was)) }).or_default().push(f.clone());
    }
    // A tag file whose photo is another one now belongs to that one.
    let with_photo: HashSet<String> = files.iter().filter(|f| !is_side(f)).map(|f| name_key(&side_of(&f.was))).collect();
    all.retain(|k, g| !with_photo.contains(k) || g.iter().any(|f| !is_side(f) || is_temporary(&f.now)));
    (all.into_values().collect(), lost)
}

/// Whether `new` is a copy of `old`, or as much of one as was made.
fn is_copy(old: &Path, new: &Path) -> bool {
    let read = |p| files::read(p, files::LARGEST);
    read(old).is_ok_and(|a| read(new).is_ok_and(|b| a.starts_with(&b)))
}

/// The groups that can't have their old names: something else has one of them, or a group that has to stay itself.
fn blocked(groups: &[Group], stuck: &HashSet<String>, there: impl Fn(&str) -> bool) -> Vec<bool> {
    let goes = |f: &&Noted| f.copy || f.was != f.now;
    let leaving: HashSet<String> = groups.iter().flatten().filter(goes).map(|f| name_key(&f.now)).collect();
    let (mut waiting, mut all, mut next) = (HashMap::<String, Vec<usize>>::new(), vec![false; groups.len()], vec![]);
    for (i, g) in groups.iter().enumerate() {
        let own: HashSet<String> = g.iter().map(|f| name_key(&f.now)).collect();
        // No photo gets the tags of another one either.
        let wanted = g.iter().filter(|f| !f.copy && goes(f)).flat_map(|f| [Some(f.was.clone()), (!is_side(f)).then(|| side_of(&f.was))]).flatten();
        for name in wanted {
            let k = name_key(&name);
            if own.contains(&k) { continue }
            if there(&name) && !leaving.contains(&k) { next.push(i) }
            waiting.entry(k).or_default().push(i);
        }
        if g.iter().any(|f| stuck.contains(&f.was)) { next.push(i) }
    }
    while let Some(i) = next.pop() {
        if std::mem::replace(&mut all[i], true) { continue }
        for f in &groups[i] { next.extend(waiting.get(&name_key(&f.now)).into_iter().flatten()) }
    }
    all
}

/// Whether a photo was cut off from its tag file.
fn is_apart(g: &Group) -> bool {
    let sides: HashSet<String> = g.iter().filter(|f| is_side(f)).map(|f| name_key(&f.now)).collect();
    !sides.is_empty() && g.iter().any(|f| !is_side(f) && !sides.contains(&name_key(&side_of(&f.now))))
}

/// Names for a whole group with a number after them. A tag file that was copied stays where others still need it.
fn numbered(g: &Group, n: usize) -> Vec<(String, String)> {
    let (photo, is_shared) = (g.iter().find(|f| !is_side(f)), g.iter().any(|f| f.copy));
    g.iter().filter(|f| !f.copy && !(is_shared && is_side(f) && f.was == f.now)).map(|f| (f.now.clone(), match photo { Some(p) if is_side(f) => side_of(&with_number(&p.was, n)), _ => with_number(&f.was, n) })).collect()
}
/// The name that a hidden file carries. It comes from the folder, so it may be no name to use, or not show what it is.
fn visible(name: &str) -> String {
    if check_name(name).is_ok() && !name.contains(unseen) { return name.into() }
    let ending = ext_of(Path::new(name));
    let is_plain = !ending.is_empty() && ending.len() <= 8 && ending.bytes().all(|b| b.is_ascii_alphanumeric());
    if is_plain { format!("Found file.{ending}") } else { "Found file".into() }
}
