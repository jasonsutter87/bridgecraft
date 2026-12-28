//! Finds the files that a catalog is about: where it says, or in the folder where the person says they are now.
use crate::{Catalog, Folder};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

/// How many photos are tried to learn which part of the old path is still the same.
const TRIED: usize = 500;
/// How many parts can come off. A path with more is a strange one.
const DEEPEST: usize = 40;

/// Each photo of the catalog that has a file, and those that don't.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub files: Vec<(usize, PathBuf)>,
    pub missing: Vec<PathBuf>,
    /// How many are in the folder of a catalog itself. Nothing may be written there, so they are left alone.
    pub inside: usize,
}

/// `drives` are the tops of this computer's drives. Nothing is read, only looked for.
pub fn find(all: &Catalog, drives: &[PathBuf], now_in: Option<&Path>, stop: &AtomicBool) -> Found {
    let places: Vec<Option<PathBuf>> = all.folders.iter().map(|f| place(f, drives)).collect();
    let (mut found, mut lost) = (Found::default(), vec![]);
    for (i, p) in all.photos.iter().enumerate() {
        if stop.load(SeqCst) { return found }
        if all.folders[p.folder as usize].in_catalog { found.inside += 1; continue }
        match file_in(places[p.folder as usize].as_deref(), &p.name) { Some(f) => found.files.push((i, f)), None => lost.push(i) }
    }
    if let Some(top) = now_in { lost = find_moved(all, top, lost, &mut found, stop) }
    // Also when an old path, a link or what the person typed leads there.
    let own: Vec<PathBuf> = all.folders.iter().filter(|f| f.in_catalog && f.path.is_absolute()).map(|f| real(&f.path)).collect();
    let before = found.files.len();
    found.files.retain(|(_, f)| !in_a_catalog(f, &own));
    found.inside += before - found.files.len();
    found.files.sort();
    found.missing = lost.into_iter().map(|i| all.folders[all.photos[i].folder as usize].path.join(&all.photos[i].name)).collect();
    found
}

/// Where a folder is. If it could be on several drives, nobody can tell which is meant, as with a backup.
fn place(f: &Folder, drives: &[PathBuf]) -> Option<PathBuf> {
    if !f.on_some_drive { return Some(f.path.clone()).filter(|p| p.is_absolute() && is_plain(p) && !asks_the_network(p)) }
    if !is_plain(&f.path) || f.path.has_root() { return None }
    let mut there: Vec<PathBuf> = drives.iter().map(|d| d.join(&f.path)).filter(|p| p.is_dir()).collect();
    there.sort();
    there.dedup();
    if there.len() == 1 { there.pop() } else { None }
}

/// Where a file or folder is without any links, if the system says so.
fn real(p: &Path) -> PathBuf { p.canonicalize().unwrap_or_else(|_| p.into()) }
/// Whether a file belongs to a catalog: one of Capture One, known by its name, or in a folder that this catalog calls its `own`.
fn in_a_catalog(file: &Path, own: &[PathBuf]) -> bool {
    const END: &str = ".cocatalog";
    let named = |p: &Path| p.components().any(|c| c.as_os_str().to_string_lossy().to_lowercase().ends_with(END));
    let there = real(file);
    named(file) || named(&there) || own.iter().any(|o| there.starts_with(o))
}

/// No way up, so that what is shown is what is meant.
fn is_plain(p: &Path) -> bool { !p.components().any(|c| c == Component::ParentDir) }

/// Windows signs in at a computer that is named in a path. A catalog of someone else's could name any, so these are
/// only looked at when the person says so.
fn asks_the_network(p: &Path) -> bool { cfg!(windows) && p.to_str().is_none_or(|t| t.starts_with(['\\', '/'])) }

fn file_in(folder: Option<&Path>, name: &str) -> Option<PathBuf> {
    let mut parts = Path::new(name).components();
    let is_name = matches!((parts.next(), parts.next()), (Some(Component::Normal(_)), None));
    folder.filter(|_| is_name).map(|f| f.join(name)).filter(|p| p.is_file())
}

/// Looks for the rest below `top`. The folders in it are the same as before, so the same number of
/// parts comes off the front of each old path: the number that finds the most. Gives those that are still lost.
fn find_moved(all: &Catalog, top: &Path, lost: Vec<usize>, found: &mut Found, stop: &AtomicBool) -> Vec<usize> {
    let parts: HashMap<u32, Vec<&str>> = lost.iter().map(|&i| all.photos[i].folder).map(|f| (f, parts_of(&all.folders[f as usize].path))).collect();
    let deepest = parts.values().map(Vec::len).max().unwrap_or(0).min(DEEPEST);
    let some: Vec<usize> = lost.iter().copied().step_by(lost.len().div_ceil(TRIED).max(1)).collect();
    let at = |i: usize, now: &HashMap<u32, PathBuf>| { let p = &all.photos[i]; file_in(now.get(&p.folder).map(PathBuf::as_path), &p.name) };
    let tries = (0..=deepest).map(|off| {
        let now = without(&parts, off, top);
        (some.iter().take_while(|_| !stop.load(SeqCst)).filter(|&&i| at(i, &now).is_some()).count(), off)
    });
    // Of two that find as many, the one that keeps more of the old path.
    let Some((_, off)) = tries.filter(|t| t.0 > 0).max_by_key(|&(n, off)| (n, std::cmp::Reverse(off))) else { return lost };
    let now = without(&parts, off, top);
    lost.into_iter().filter(|&i| match at(i, &now) { Some(f) if !stop.load(SeqCst) => { found.files.push((i, f)); false } _ => true }).collect()
}

/// Where each folder would be below `top`, without the first `off` parts of its path. Not where two of them
/// would become one, since a photo could then get the stars of another with the same name.
fn without(parts: &HashMap<u32, Vec<&str>>, off: usize, top: &Path) -> HashMap<u32, PathBuf> {
    let left = |p: &Vec<&str>| p.get(off..).map(|l| l.iter().fold(top.to_path_buf(), |d, part| d.join(part)));
    let mut times: HashMap<PathBuf, usize> = HashMap::new();
    for l in parts.values().filter_map(left) { *times.entry(l).or_default() += 1 }
    parts.iter().filter_map(|(f, p)| left(p).filter(|l| times[l] == 1).map(|l| (*f, l))).collect()
}

/// The catalog may be from another system, so both kinds of slash count.
fn parts_of(p: &Path) -> Vec<&str> { p.to_str().unwrap_or("").split(['/', '\\']).filter(|s| !s.is_empty() && *s != ".." && *s != "." && !s.ends_with(':')).collect() }
