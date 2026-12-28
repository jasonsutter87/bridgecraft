//! Finds the files that a catalog is about: where it says, or in the folder where the person says they are now.
use crate::{Catalog, Folder};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

/// How many photos are tried to learn which part of the old path is still the same.
const TRIED: usize = 500;

/// Each photo of the catalog that has a file, and how many don't.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found { pub files: Vec<(usize, PathBuf)>, pub missing: Vec<PathBuf> }

/// `drives` are the tops of this computer's drives. Nothing is read, only looked for.
pub fn find(all: &Catalog, drives: &[PathBuf], now_in: Option<&Path>, stop: &AtomicBool) -> Found {
    let places: Vec<Option<PathBuf>> = all.folders.iter().map(|f| place(f, drives)).collect();
    let (mut found, mut lost) = (Found::default(), vec![]);
    for (i, p) in all.photos.iter().enumerate() {
        if stop.load(SeqCst) { return found }
        match file_in(places[p.folder as usize].as_deref(), &p.name) { Some(f) => found.files.push((i, f)), None => lost.push(i) }
    }
    if let Some(top) = now_in { lost = find_moved(all, top, lost, &mut found, stop) }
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
    let shared = shared_start(parts.values());
    let at = |i: usize, off: usize| {
        let p = &all.photos[i];
        file_in(Some(&parts[&p.folder][off..].iter().fold(top.to_path_buf(), |d, part| d.join(part))), &p.name)
    };
    let some: Vec<usize> = lost.iter().copied().step_by(lost.len().div_ceil(TRIED).max(1)).collect();
    let tries = (0..=shared).map(|off| (some.iter().take_while(|_| !stop.load(SeqCst)).filter(|&&i| at(i, off).is_some()).count(), off));
    // Of two that find as many, the one that keeps more of the old path.
    let Some((_, off)) = tries.filter(|t| t.0 > 0).max_by_key(|&(n, off)| (n, std::cmp::Reverse(off))) else { return lost };
    lost.into_iter().filter(|&i| match at(i, off) { Some(f) if !stop.load(SeqCst) => { found.files.push((i, f)); false } _ => true }).collect()
}

/// The catalog may be from another system, so both kinds of slash count.
fn parts_of(p: &Path) -> Vec<&str> { p.to_str().unwrap_or("").split(['/', '\\']).filter(|s| !s.is_empty() && *s != ".." && *s != "." && !s.ends_with(':')).collect() }

/// How many parts all of them begin with.
fn shared_start<'a>(all: impl Iterator<Item = &'a Vec<&'a str>> + Clone) -> usize {
    let Some(first) = all.clone().next() else { return 0 };
    all.map(|p| p.iter().zip(first).take_while(|(a, b)| a == b).count()).min().unwrap_or(0)
}
