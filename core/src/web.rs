//! What the browser version has in place of parts of the computer.
pub mod attributes;

use crate::disk;
use crate::fsutil::{is_taken, with_number};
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
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        let free = (1..).map(|n| Path::new(TRASH).join(with_number(&name, n))).find(|to| !is_taken(to)).unwrap_or_default();
        disk::rename(p, &free)
    }
}
