//! What the system and other apps keep beside a file's contents, such as Finder
//! tags, comments, access rules and where a download came from. A saved file is
//! a new file to the disk, so all of it has to be brought along.
//!
//! All unsafe code for reading and saving files is here.
use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::path::Path;

/// Opens a file without waiting, as a pipe nobody writes to would make us do.
#[cfg(unix)]
pub fn open_at_once(file: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    const TRIES: u32 = 20;
    for _ in 1..TRIES {
        match OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY).open(file) {
            // Linux says this when a file server has to give up its hold on the file first.
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(std::time::Duration::from_millis(50)),
            done => return done,
        }
    }
    Err(io::ErrorKind::ResourceBusy.into())
}
/// Reading may wait again: a file can be on a network, or not downloaded yet.
#[cfg(unix)]
pub fn may_wait(f: &File) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    // SAFETY: the file is open for both calls, and these only read and set its flags.
    let done = unsafe { let flags = libc::fcntl(f.as_raw_fd(), libc::F_GETFL); libc::fcntl(f.as_raw_fd(), libc::F_SETFL, flags & !libc::O_NONBLOCK) };
    if done == -1 { Err(io::Error::last_os_error()) } else { Ok(()) }
}
/// Windows doesn't wait for pipes when it opens them.
#[cfg(windows)]
pub fn open_at_once(file: &Path) -> io::Result<File> { File::open(file) }
#[cfg(windows)]
pub fn may_wait(_: &File) -> io::Result<()> { Ok(()) }

/// Prepares a new file that no one else can open more freely than the old one.
#[cfg(unix)]
pub fn as_private(new: &mut OpenOptions, old: &Metadata) {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    new.mode(old.permissions().mode());
}
/// For what only this user should read. On Windows the user's own folder sees to that.
pub fn for_us_only(new: &mut OpenOptions) {
    #[cfg(unix)]
    { use std::os::unix::fs::OpenOptionsExt; new.mode(0o600); }
    #[cfg(windows)]
    { let _ = new; }
}
/// The same for a file or folder that is there already. A disk without such rules keeps its own.
pub fn close_to_others(path: &Path) {
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt;
      let mode = if path.is_dir() { 0o700 } else { 0o600 };
      let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)); }
    #[cfg(windows)]
    { let _ = path; }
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
    let Ok(old) = crate::files::open(old) else { return };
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

/// Gives a file or folder a new name, and fails if anything already has it: a
/// link that leads nowhere too, and a file that appeared a moment ago.
/// `Unsupported` if this disk or system has no way to promise that.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let text = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes());
    let (from, to) = (text(from)?, text(to)?);
    // SAFETY: both names are live, zero-ended strings.
    #[cfg(target_os = "macos")]
    let done = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
    // SAFETY: the same, and the names are taken as they are.
    #[cfg(target_os = "linux")]
    let done = unsafe { libc::syscall(libc::SYS_renameat2, libc::AT_FDCWD, from.as_ptr(), libc::AT_FDCWD, to.as_ptr(), libc::RENAME_NOREPLACE) };
    if done == 0 { return Ok(()) }
    let e = io::Error::last_os_error();
    let cannot = e.raw_os_error().is_some_and(|n| n == libc::EINVAL || n == libc::ENOTSUP || n == libc::ENOSYS);
    Err(if cannot { io::ErrorKind::Unsupported.into() } else { e })
}
#[cfg(windows)]
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVE_FILE_FLAGS};
    // The plain form of a path has a length limit; the one Rust gives for a folder doesn't.
    let long = |p: &Path| -> io::Result<HSTRING> {
        let p = std::path::absolute(p)?;
        let folder = p.parent().and_then(|d| std::fs::canonicalize(d).ok());
        Ok(folder.zip(p.file_name()).map_or(HSTRING::from(p.as_path()), |(d, n)| HSTRING::from(d.join(n).as_path())))
    };
    let (from, to) = (long(from)?, long(to)?);
    // SAFETY: both names are live, zero-ended strings. No flags: it neither replaces nor copies.
    unsafe { MoveFileExW(&from, &to, MOVE_FILE_FLAGS(0)) }.map_err(|e| io::Error::from_raw_os_error(e.code().0 & 0xFFFF))
}
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn rename_new(_: &Path, _: &Path) -> io::Result<()> { Err(io::ErrorKind::Unsupported.into()) }

/// Keeps other copies of BridgeCraft from replacing this file until the result is
/// dropped. `ResourceBusy` if one is doing so now; `None` where the disk can't tell.
#[cfg(unix)]
pub fn hold(file: &Path) -> io::Result<Option<File>> {
    let f = crate::files::open(file)?;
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
