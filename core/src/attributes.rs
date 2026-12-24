//! What the system and other apps keep beside a file's contents, such as Finder
//! tags, comments, access rules and where a download came from. A saved file is
//! a new file to the disk, so all of it has to be brought along.
//!
//! All unsafe code for saving files is here.
use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::path::Path;

/// Prepares a new file that no one else can open more freely than the old one.
#[cfg(unix)]
pub fn as_private(new: &mut OpenOptions, old: &Metadata) {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    new.mode(old.permissions().mode());
}
/// Windows keeps marks such as Hidden in the file itself.
#[cfg(windows)]
pub fn as_private(new: &mut OpenOptions, old: &Metadata) {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    const HIDDEN_SYSTEM_ARCHIVE: u32 = 0x2 | 0x4 | 0x20;
    new.attributes(old.file_attributes() & HIDDEN_SYSTEM_ARCHIVE);
}

/// Copies them to the new file before it takes the old one's place. Not every
/// disk can hold them; if one can't, the contents still matter more.
#[cfg(unix)]
pub fn copy(old: &Path, new: &File) {
    use xattr::FileExt;
    #[cfg(target_os = "macos")]
    copy_access_rules(old, new);
    for name in xattr::list(old).into_iter().flatten() {
        if let Ok(Some(value)) = xattr::get(old, &name) { let _ = new.set_xattr(&name, &value); }
    }
}
/// Windows brings them along in `swap`.
#[cfg(windows)]
pub fn copy(_: &Path, _: &File) {}

/// Goes first: even when asked for access rules only, macOS also rewrites where a
/// download came from and when. The exact attribute is put back after this.
#[cfg(target_os = "macos")]
fn copy_access_rules(old: &Path, new: &File) {
    use std::os::fd::AsRawFd;
    let Ok(old) = File::open(old) else { return };
    // SAFETY: both files stay open for the whole call, and a null state means defaults.
    unsafe { libc::fcopyfile(old.as_raw_fd(), new.as_raw_fd(), std::ptr::null_mut(), libc::COPYFILE_ACL) };
}

/// Puts `new` in the place of `old` in one step.
#[cfg(not(windows))]
pub fn swap(new: &Path, old: &Path) -> io::Result<()> { std::fs::rename(new, old) }
#[cfg(windows)]
pub fn swap(new: &Path, old: &Path) -> io::Result<()> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Storage::FileSystem::{ReplaceFileW, REPLACE_FILE_FLAGS};
    if old.exists() {
        // SAFETY: both names are live, zero-ended strings; there is no backup, and the rest must be empty.
        let done = unsafe { ReplaceFileW(&HSTRING::from(old), &HSTRING::from(new), PCWSTR::null(), REPLACE_FILE_FLAGS(0), None, None) };
        if done.is_ok() { return Ok(()) }
        // Some disks, such as those of cameras and networks, can't do this. A rename can still save the contents.
    }
    std::fs::rename(new, old)
}

/// Keeps other copies of BridgeCraft from replacing this file until the result is
/// dropped. `ResourceBusy` if one is doing so now; `None` where the disk can't tell.
#[cfg(unix)]
pub fn hold(file: &Path) -> io::Result<Option<File>> {
    let f = File::open(file)?;
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(std::fs::TryLockError::WouldBlock) => Err(io::ErrorKind::ResourceBusy.into()),
        Err(std::fs::TryLockError::Error(_)) => Ok(None),
    }
}
/// On Windows a lock would stop other apps from reading. Being the only one with
/// the file open for writing does the same for us and lets them read.
#[cfg(windows)]
pub fn hold(file: &Path) -> io::Result<Option<File>> {
    use std::os::windows::fs::OpenOptionsExt;
    const SHARE_READ_AND_DELETE: u32 = 0x1 | 0x4;
    const IN_USE: i32 = 32;
    match OpenOptions::new().write(true).share_mode(SHARE_READ_AND_DELETE).open(file) {
        Ok(f) => Ok(Some(f)),
        Err(e) if e.raw_os_error() == Some(IN_USE) => Err(io::ErrorKind::ResourceBusy.into()),
        Err(_) => Ok(None),
    }
}
