//! What the browser version has in place of parts of the computer.
pub mod attributes;

use crate::disk;
use crate::fsutil::free_name;
use std::io;
use std::path::Path;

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
