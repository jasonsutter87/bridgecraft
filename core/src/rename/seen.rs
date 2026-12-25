//! What can be seen in a folder now, compared with the notes of a rename: whether a file is
//! still the noted one, and how far the rename came.
use super::notes::{Look, Noted, Page};
use super::{is_sidecar, key};
use crate::disk as fs;
use crate::fsutil::is_temporary;
use crate::meta::sidecar;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

pub(super) fn name_key(name: &str) -> String { key(Path::new(name)) }
pub(super) fn is_side(f: &Noted) -> bool { is_sidecar(Path::new(&f.was)) }
pub(super) fn side_of(name: &str) -> String { sidecar(Path::new(name)).to_string_lossy().into_owned() }

/// The names in a folder, as they are written there, and for disks that ignore case.
pub(super) struct Listing { pub dir: PathBuf, pub names: HashSet<String>, pub loosely: HashSet<String> }
impl Listing {
    pub fn of(dir: &Path) -> io::Result<Listing> {
        let names = fs::read_dir(dir)?.map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned())).collect::<io::Result<HashSet<_>>>()?;
        // It had files a moment ago. This is what an unplugged disk leaves behind.
        if names.is_empty() { return Err(io::ErrorKind::NotFound.into()) }
        Ok(Listing { dir: dir.into(), loosely: names.iter().map(|n| name_key(n)).collect(), names })
    }
    /// Some disks write accents their own way, so what isn't listed at all is asked for.
    pub fn look(&self, name: &str) -> Option<Look> { if self.names.contains(name) || !self.loosely.contains(&name_key(name)) { Look::at(&self.dir.join(name)) } else { None } }
    pub fn has(&self, f: &Noted) -> bool { self.look(&f.now).is_some() }
    /// Whether it is the noted file that has this name now, and not one that got it since. A hidden name is given only once.
    pub fn is(&self, f: &Noted, name: &str) -> bool { self.look(name).is_some_and(|l| is_temporary(name) || f.can_be(&l)) }
}

/// Whether each of these files is seen where it is thought to be. Tags may have changed since.
pub(super) fn is_in_place(list: &Listing, files: &[Noted]) -> bool { files.iter().all(|f| list.look(&f.now).is_some_and(|l| is_side(f) || f.can_be(&l))) }
/// How many of them can't be seen there. Nothing if the folder can't be read.
pub(super) fn misnamed(dir: &Path, files: &[Noted]) -> Option<usize> { Listing::of(dir).ok().map(|l| files.iter().filter(|f| !is_in_place(&l, std::slice::from_ref(f))).count()) }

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
pub(super) fn reached(list: &Listing, page: &Page) -> (usize, usize) {
    /// What should be behind a name: nothing, a copy, or this file.
    #[derive(Clone, Copy)]
    enum Behind<'a> { Nothing, Copy, File(&'a Look) }
    let mut behind: HashMap<&str, Behind> = page.ops.iter().flat_map(|op| [&*op.from, &op.to]).map(|n| (n, Behind::Nothing)).collect();
    for f in &page.files { behind.insert(&f.now, f.look.as_ref().map_or(Behind::Copy, Behind::File)); }
    let there: HashMap<&str, Look> = behind.keys().filter_map(|n| Some((*n, list.look(n)?))).collect();
    // How much is wrong with a name: first for hidden ones, then for others.
    let wrong = |name: &str, b: Behind| {
        let n = match (b, there.get(name)) { (Behind::Nothing, None) | (Behind::Copy, Some(_)) => 0, (Behind::File(a), Some(b)) => a.distance(b), _ => Look::ANOTHER };
        if is_temporary(name) { (n, 0) } else { (0, n) }
    };
    let mut sum = behind.iter().map(|(n, b)| wrong(n, *b)).fold((0_i64, 0_i64), |a, b| (a.0 + b.0, a.1 + b.1));
    let mut best = (sum, 0, 0);
    // Each part changes what is behind two names, so only those are counted again.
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
