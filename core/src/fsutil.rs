//! Safe file replacement: a reader sees the old bytes or the new ones, never half.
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
    let tmp = temp_beside(&target);
    let result = (|| {
        let mut f: File = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(bytes)?;
        if let Ok(m) = fs::metadata(&target) {
            if m.permissions().readonly() {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the file is locked"));
            }
            f.set_permissions(m.permissions())?;
            keep_created(&f, &m);
        }
        f.sync_all()?;
        drop(f); // Windows won't always rename an open file
        fs::rename(&tmp, &target)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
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
