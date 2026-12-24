//! Safe file replacement: a reader sees the old bytes or the new ones, never half.
use crate::attributes;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// An unused hidden name beside `path`, on the same volume so rename is atomic.
pub fn temp_beside(path: &Path) -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!(".bridgecraft-{}-{n}.tmp", std::process::id()))
}

pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    // Follow symlinks, so the link survives and its target is updated.
    let target = if path.exists() { fs::canonicalize(path)? } else { path.to_path_buf() };
    let old = fs::metadata(&target).ok();
    if old.as_ref().is_some_and(|m| m.permissions().readonly()) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the file is locked"));
    }
    let tmp = temp_beside(&target);
    let result = write_new(&tmp, bytes, &target, old.as_ref()).and_then(|_| attributes::swap(&tmp, &target));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Copies a small file, attributes and all, to a name that must be free.
pub fn copy_new(from: &Path, to: &Path) -> io::Result<()> {
    let result = fs::read(from).and_then(|b| write_new(to, &b, from, fs::metadata(from).ok().as_ref()));
    if result.as_ref().is_err_and(|e| e.kind() != io::ErrorKind::AlreadyExists) { let _ = fs::remove_file(to); }
    result
}

/// The whole new file, on the disk for good, and otherwise like the `old` one.
fn write_new(tmp: &Path, bytes: &[u8], target: &Path, old: Option<&fs::Metadata>) -> io::Result<()> {
    let mut how = OpenOptions::new();
    how.write(true).create_new(true);
    if let Some(m) = old { attributes::as_private(&mut how, m) }
    let mut f = how.open(tmp)?;
    f.write_all(bytes)?;
    if let Some(m) = old {
        attributes::copy(target, &f);
        f.set_permissions(m.permissions())?;
        keep_created(&f, m);
    }
    // The file is closed on return: Windows won't always rename an open one.
    f.sync_all()
}

/// A replaced file is a new file to the disk. Keep the date the old one was
/// created where the system allows it; if that fails, the bytes still matter more.
#[cfg(any(windows, target_os = "macos"))]
fn keep_created(f: &File, old: &fs::Metadata) {
    #[cfg(target_os = "macos")]
    use std::os::macos::fs::FileTimesExt;
    #[cfg(windows)]
    use std::os::windows::fs::FileTimesExt;
    if let Ok(t) = old.created() { let _ = f.set_times(fs::FileTimes::new().set_created(t)); }
}
#[cfg(not(any(windows, target_os = "macos")))]
fn keep_created(_: &File, _: &fs::Metadata) {}
