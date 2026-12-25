//! Hidden files that a rename left behind without notes, say from another computer. Each gets
//! the name it carries, with a number if that is taken.
use super::back::CutOff;
use super::notes::Noted;
use super::plan_back::written;
use super::seen::{name_key, side_of, Listing};
use super::{check_name, is_sidecar};
use crate::entry::ext_of;
use crate::fsutil::{carried, unseen, with_number};
use crate::{clock, disk as fs};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, SystemTime};

/// They wait until nothing happened here for a while: another computer may be renaming.
pub(super) fn found(list: &Listing, mut ours: Vec<String>) -> Option<CutOff> {
    ours.retain(|n| carried(n).is_some() && list.names.contains(n));
    if ours.is_empty() || !is_quiet(&list.dir, &ours) { return None }
    // Tag files come first, and never go to a photo that is there: it may have others.
    ours.sort_by_key(|n| (!is_sidecar(Path::new(carried(n).unwrap_or(n))), n.clone()));
    let tags: HashSet<String> = list.names.iter().map(|n| name_key(&side_of(n))).collect();
    let mut taken = list.loosely.clone();
    // The last number that each name got, so that many of one name don't all count from 1.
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
    let changes = files.iter().map(|f| (f.now.clone(), Some(f.was.clone()))).collect();
    Some(CutOff { is_known: false, ..written(&list.dir, files, changes) })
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
