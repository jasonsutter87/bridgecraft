//! Moving files to the system Trash or Recycle Bin. Nothing here deletes for good.
use crate::tr;
use crate::drives::{holds_a_drive, is_drive};
use crate::fsutil::{is_taken, name_of};
use crate::meta::{by_sidecar, sidecar};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub const NAME: &str = if cfg!(windows) { "Recycle Bin" } else { "Trash" };

/// Each file with the sidecar that leaves along with it. RAW photos can share
/// one: it goes with the last of them, and stays if any of them stays.
pub fn with_sidecars(files: &[PathBuf]) -> Vec<(PathBuf, Option<PathBuf>)> {
    // Only where there is one: reading a large folder again for each of many files takes hours.
    let folders: HashSet<_> = files.iter().filter(|f| is_taken(&sidecar(f))).filter_map(|f| f.parent()).collect();
    with_sides(files, folders.into_iter().flat_map(by_sidecar))
}

fn with_sides(files: &[PathBuf], sides: impl Iterator<Item = (PathBuf, Vec<PathBuf>)>) -> Vec<(PathBuf, Option<PathBuf>)> {
    let place: HashMap<&PathBuf, usize> = files.iter().enumerate().map(|(i, f)| (f, i)).collect();
    let mut all: Vec<_> = files.iter().map(|f| (f.clone(), None)).collect();
    for (side, users) in sides {
        // `None` as soon as one of them isn't leaving.
        let places: Option<Vec<usize>> = users.iter().map(|u| place.get(u).copied()).collect();
        if let Some(last) = places.and_then(|p| p.into_iter().max()) { all[last].1 = Some(side) }
    }
    all
}

fn no_drives(files: &[PathBuf]) -> Result<(), String> {
    if let Some(d) = files.iter().find(|f| is_drive(f)) { return Err(tr!("{name}: it is a drive", name = name_of(d))) }
    if let Some(d) = files.iter().find(|f| holds_a_drive(f)) { return Err(tr!("{name}: there is a drive in this folder. Eject it first", name = name_of(d))) }
    Ok(())
}

/// Stops at the first file that can't be moved and says which one it was.
pub fn to_trash(files: &[PathBuf]) -> Result<(), String> {
    no_drives(files)?;
    let mut bin = Bin::new();
    for (file, side) in with_sidecars(files) {
        for p in [Some(file), side].into_iter().flatten() { bin.take(&p).map_err(|e| format!("{}: {e}", name_of(&p)))? }
    }
    Ok(())
}

#[cfg(target_arch = "wasm32")]
use crate::web::Bin;

#[cfg(not(target_arch = "wasm32"))]
struct Bin(trash::TrashContext);
#[cfg(not(target_arch = "wasm32"))]
impl Bin {
    fn new() -> Bin {
        #[allow(unused_mut)]
        let mut bin = trash::TrashContext::default();
        // The other way drives Finder by script, which needs the user's permission.
        #[cfg(target_os = "macos")]
        trash::macos::TrashContextExtMacos::set_delete_method(&mut bin, trash::macos::DeleteMethod::NsFileManager);
        Bin(bin)
    }
    fn take(&mut self, p: &std::path::Path) -> Result<(), trash::Error> { self.0.delete(p) }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn no_drive_goes_to_the_trash_inside_a_folder() {
        let d = tempfile::tempdir().unwrap();
        assert!(no_drives(&[d.path().into()]).is_ok());
        assert!(no_drives(&[d.path().into(), "/".into()]).unwrap_err().contains("it is a drive"));
        // Every system has something mounted in a folder of its own.
        let Some(around) = crate::drives::folder_around_a_mount() else { return };
        assert!(no_drives(&[around]).unwrap_err().contains("in this folder"));
    }
}

#[cfg(test)]
mod many {
    use super::*;
    /// Would take minutes if each file were looked for in a list of the others.
    #[test]
    fn a_great_many_files_find_their_sidecars() {
        let files: Vec<PathBuf> = (0..100_000).map(|n| format!("/photos/{n}.jpg").into()).collect();
        let side = |f: &PathBuf| f.with_extension("jpg.xmp");
        let all = with_sides(&files, files.iter().rev().map(|f| (side(f), vec![f.clone()])));
        assert!(all.iter().zip(&files).all(|((f, s), was)| f == was && *s == Some(side(f))));
    }
}
