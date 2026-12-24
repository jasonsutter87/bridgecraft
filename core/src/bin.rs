//! Moving files to the system Trash or Recycle Bin. Nothing here deletes for good.
use crate::meta::sidecar;
use std::path::{Path, PathBuf};

pub const NAME: &str = if cfg!(windows) { "Recycle Bin" } else { "Trash" };

/// The sidecar that should leave with `file`, unless a file that stays behind
/// shares it: `IMG_1.cr3` and `IMG_1.dng` both use `IMG_1.xmp`.
pub fn own_sidecar(file: &Path, leaving: &[PathBuf]) -> Option<PathBuf> {
    let side = sidecar(file);
    if file.is_dir() || !side.is_file() { return None }
    let mut others = std::fs::read_dir(file.parent()?).ok()?.flatten().map(|e| e.path());
    let shared = others.any(|p| p != file && p != side && !leaving.contains(&p) && p.is_file() && sidecar(&p) == side);
    (!shared).then_some(side)
}

/// Stops at the first file that can't be moved and says which one it was.
pub fn discard(files: &[PathBuf]) -> Result<(), String> {
    #[allow(unused_mut)]
    let mut bin = trash::TrashContext::default();
    // The other way drives Finder by script, which needs the user's permission.
    #[cfg(target_os = "macos")]
    trash::macos::TrashContextExtMacos::set_delete_method(&mut bin, trash::macos::DeleteMethod::NsFileManager);
    for f in files {
        let side = own_sidecar(f, files);
        for p in [Some(f), side.as_ref()].into_iter().flatten() {
            bin.delete(p).map_err(|e| format!("{}: {e}", p.display()))?;
        }
    }
    Ok(())
}
