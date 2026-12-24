//! The only way BridgeCraft reads files. A name can lead to a device that never
//! ends or a pipe that never answers, and a file can be larger than memory.
use crate::attributes;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

/// The largest file read whole: a picture whose tags are saved inside it.
pub const LARGEST: u64 = 1024 * 1024 * 1024;

/// Opens an ordinary file, or the one a link leads to, and nothing else.
pub fn open(path: &Path) -> io::Result<File> {
    let check = |m: fs::Metadata| if m.is_file() { Ok(()) } else { Err(io::Error::new(io::ErrorKind::InvalidInput, "it is not an ordinary file")) };
    // Asked first, because opening a device can already do something.
    check(fs::metadata(path)?)?;
    let f = attributes::open_at_once(path)?;
    // Asked again, now that nothing else can take its place.
    check(f.metadata()?)?;
    attributes::may_wait(&f)?;
    Ok(f)
}

/// All of a file, or an error if there is more than `most`.
pub fn read(path: &Path, most: u64) -> io::Result<Vec<u8>> {
    let f = open(path)?;
    let too_large = || io::Error::new(io::ErrorKind::FileTooLarge, "it is too large to read safely");
    if f.metadata()?.len() > most { return Err(too_large()) }
    let mut b = Vec::new();
    // It may still be growing.
    f.take(most + 1).read_to_end(&mut b)?;
    if b.len() as u64 > most { Err(too_large()) } else { Ok(b) }
}

pub fn text(path: &Path, most: u64) -> io::Result<String> {
    String::from_utf8(read(path, most)?).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "it is not readable text"))
}
