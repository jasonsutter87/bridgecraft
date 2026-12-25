//! What the browser version has in place of parts of the computer.
pub mod attributes;

use crate::disk;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

const TRASH: &str = "/Trash";

/// The Trash is a folder like any other here, so what is in it can be looked at.
#[derive(Default)]
pub struct Bin;
impl Bin {
    pub fn new() -> Bin { Bin }
    pub fn take(&mut self, p: &Path) -> io::Result<()> {
        disk::create_dir_all(Path::new(TRASH))?;
        disk::rename(p, &free_name(Path::new(TRASH), p.file_name().unwrap_or_default()))
    }
}

/// This name in the folder, with a number after it if it is taken.
pub fn free_name(folder: &Path, name: &OsStr) -> PathBuf {
    let (first, name) = (folder.join(name), Path::new(name));
    if !disk::there_is(&first) { return first }
    let stem = name.file_stem().unwrap_or_default().to_string_lossy();
    let ending = name.extension().map_or(String::new(), |e| format!(".{}", e.to_string_lossy()));
    (2..).map(|n| folder.join(format!("{stem} {n}{ending}"))).find(|p| !disk::there_is(p)).unwrap_or(first)
}
