//! Moving files to the system Trash or Recycle Bin. Nothing here deletes for good.
use crate::drives::{holds_a_drive, is_drive};
use crate::fsutil::name_of;
use crate::meta::by_sidecar;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub const NAME: &str = if cfg!(windows) { "Recycle Bin" } else { "Trash" };

/// Each file with the sidecar that leaves along with it. RAW photos can share
/// one: it goes with the last of them, and stays if any of them stays.
pub fn with_sidecars(files: &[PathBuf]) -> Vec<(PathBuf, Option<PathBuf>)> {
    let mut side_of = HashMap::new();
    for dir in files.iter().filter_map(|f| f.parent()).collect::<HashSet<_>>() {
        for (side, users) in by_sidecar(dir) {
            if !users.iter().all(|u| files.contains(u)) { continue }
            if let Some(last) = files.iter().rfind(|f| users.contains(f)) { side_of.insert(last, side); }
        }
    }
    files.iter().map(|f| (f.clone(), side_of.get(f).cloned())).collect()
}

fn no_drives(files: &[PathBuf]) -> Result<(), String> {
    if let Some(d) = files.iter().find(|f| is_drive(f)) { return Err(format!("{}: it is a drive", name_of(d))) }
    if let Some(d) = files.iter().find(|f| holds_a_drive(f)) { return Err(format!("{}: there is a drive in this folder. Eject it first", name_of(d))) }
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
