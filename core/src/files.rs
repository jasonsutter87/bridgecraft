//! The only way BridgeCraft reads files. A name can lead to a device that never
//! ends or a pipe that never answers, and a file can be larger than memory. It can
//! also be online only: listed here, with its contents still in the cloud. Reading
//! one would download it, so nothing here does, except `fetch`.
use crate::words::t;
use crate::{attributes, disk as fs};
pub use crate::attributes::room;
use crate::disk::{File, Metadata};
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// The largest file read whole: a picture whose tags are saved inside it.
pub const LARGEST: u64 = 1024 * 1024 * 1024;

/// Why a file isn't read.
pub fn online_only() -> &'static str { t("it is online only, so it has to be downloaded first") }

/// What the system says about a file, or the one a link leads to, and whether its
/// contents are online only. Never opens the file for reading, so it downloads nothing.
pub fn about(path: &Path) -> io::Result<(Metadata, bool)> {
    #[cfg(windows)]
    if let Some(path) = attributes::recalled(path) {
        // Even a look at the file itself could fetch it. Its folder knows enough.
        let same = |i: &fs::DirEntry| Some(i.file_name().as_os_str()) == path.file_name();
        let item = path.parent().map(fs::read_dir).transpose()?.into_iter().flatten().flatten().find(same).ok_or(io::ErrorKind::NotFound)?;
        return Ok((item.metadata()?, true));
    }
    let m = fs::metadata(path)?;
    let online = m.is_file() && (attributes::is_online_only(&m) || pretended(path));
    Ok((m, online))
}

/// The same for an item of a folder's listing.
pub fn about_item(item: &fs::DirEntry) -> io::Result<(Metadata, bool)> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let m = item.metadata()?;
        if attributes::listed_as_online_only(m.file_attributes()) { return Ok((m, true)) }
        // Only a link needs a second look, at what it leads to.
        if !m.is_symlink() { let online = m.is_file() && (attributes::is_online_only(&m) || pretended(&item.path())); return Ok((m, online)) }
    }
    about(&item.path())
}

pub fn is_online_only(path: &Path) -> bool { about(path).is_ok_and(|a| a.1) }

/// Only the system can make a real online-only file, so tests make do with this: a
/// hidden file beside it, `.name.online`. Released versions of the app don't look for it.
#[cfg(debug_assertions)]
fn mark(path: &Path) -> std::path::PathBuf {
    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(".online");
    path.with_file_name(name)
}
#[cfg(debug_assertions)]
fn pretended(path: &Path) -> bool { fs::there_is(&mark(path)) }
#[cfg(not(debug_assertions))]
fn pretended(_: &Path) -> bool { false }

/// Downloads an online-only file by reading all of it, as the system then keeps it
/// here. Only for when a person asked for this very file. `Ok(false)` if `stop` was
/// set meanwhile.
pub fn fetch(path: &Path, stop: &AtomicBool) -> io::Result<bool> {
    const PIECE: usize = 1024 * 1024;
    attributes::allow_downloads();
    if !about(path)?.0.is_file() { return Err(io::ErrorKind::InvalidInput.into()) }
    let (mut f, mut piece) = (File::open(path)?, vec![0; PIECE]);
    loop {
        if stop.load(Ordering::SeqCst) { return Ok(false) }
        match f.read(&mut piece) {
            Ok(0) => break,
            Err(e) if e.kind() != io::ErrorKind::Interrupted => return Err(e),
            _ => {}
        }
    }
    #[cfg(debug_assertions)]
    {
        let m = mark(path);
        let _ = fs::remove_file(&m);
    }
    Ok(true)
}

/// Opens an ordinary file, or the one a link leads to, and nothing else.
pub fn open(path: &Path) -> io::Result<File> {
    let check = |(m, online): (Metadata, bool)| if !m.is_file() { Err(io::Error::new(io::ErrorKind::InvalidInput, t("it is not an ordinary file"))) }
        else if online { Err(io::Error::other(online_only())) } else { Ok(()) };
    // Asked first, because opening a device can already do something.
    check(about(path)?)?;
    let f = attributes::open_at_once(path)?;
    // Asked again, now that nothing else can take its place.
    let m = f.metadata()?;
    let online = attributes::is_online_only(&m);
    check((m, online))?;
    attributes::may_wait(&f)?;
    Ok(f)
}

/// Opens an ordinary file whose online-only state is already known from its folder listing
/// (`Entry`), so the first look at it needs no metadata request of its own. The caller must have
/// seen it listed as a file. The opened file is checked again: it must be an ordinary file and
/// not online only.
pub fn open_known(path: &Path, listed_online_only: bool) -> io::Result<File> {
    if listed_online_only { return Err(io::Error::other(online_only())) }
    let f = attributes::open_at_once(path)?;
    let m = f.metadata()?;
    if !m.is_file() { return Err(io::Error::new(io::ErrorKind::InvalidInput, t("it is not an ordinary file"))) }
    if attributes::is_online_only(&m) { return Err(io::Error::other(online_only())) }
    attributes::may_wait(&f)?;
    Ok(f)
}

/// All of a file, or an error if there is more than `most`.
pub fn read(path: &Path, most: u64) -> io::Result<Vec<u8>> {
    let f = open(path)?;
    let too_large = || io::Error::new(io::ErrorKind::FileTooLarge, t("it is too large to read safely"));
    if f.metadata()?.len() > most { return Err(too_large()) }
    let mut b = Vec::new();
    // It may still be growing.
    f.take(most + 1).read_to_end(&mut b)?;
    if b.len() as u64 > most { Err(too_large()) } else { Ok(b) }
}

/// Copies an ordinary file with all that the system keeps about it, and says how many bytes that was.
/// The new name must be one of our own: what has it already is replaced.
pub fn copy(from: &Path, to: &Path) -> io::Result<u64> {
    open(from)?;
    fs::copy(from, to)
}

pub fn text(path: &Path, most: u64) -> io::Result<String> {
    String::from_utf8(read(path, most)?).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, t("it is not readable text")))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    /// The system's own files say they are empty and aren't, like one that grows while it is read.
    #[test]
    fn a_file_with_more_in_it_than_it_said_is_noticed() {
        let maps = std::path::Path::new("/proc/self/maps");
        assert!(super::read(maps, 100).is_err());
        assert!(super::read(maps, super::LARGEST).unwrap().len() > 100);
    }
}
