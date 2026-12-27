//! Safe file replacement: a reader sees the old bytes or the new ones, never half.
use crate::words::t;
use crate::{attributes, background, disk as fs, files};
use crate::entry::{stamp, Stamp};
use crate::disk::{File, OpenOptions};
use std::ffi::OsStr;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static NEXT: AtomicU64 = AtomicU64::new(0);

pub use attributes::close_to_others;

const OURS: &str = ".bridgecraft-";
/// An unused hidden name beside `path`, on the same volume so rename is atomic.
pub fn temp_beside(path: &Path) -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!("{OURS}{}-{n}.tmp", program()))
}
/// Two copies of BridgeCraft never use the same name.
#[cfg(not(target_arch = "wasm32"))]
fn program() -> u32 { std::process::id() }
/// In a page there is only one.
#[cfg(target_arch = "wasm32")]
fn program() -> u32 { 0 }
/// The same for a file that only waits there for its new name. It carries its own, so that nobody has to guess it.
pub fn temp_carrying(path: &Path) -> PathBuf {
    /// Most disks allow 255 bytes in all.
    const LONGEST: usize = 200;
    let (stem, ending) = (path.file_stem().unwrap_or_default().to_string_lossy(), path.extension().map_or(String::new(), |e| format!(".{}", e.to_string_lossy())));
    // Not a name that `sweep` takes for an unfinished copy: this is the only file.
    let Some(room) = LONGEST.checked_sub(ending.len()) else { return temp_beside(path).with_extension("kept.tmp") };
    let kept = (0..=room.min(stem.len())).rev().find(|&n| stem.is_char_boundary(n)).unwrap_or(0);
    let tmp = temp_beside(path);
    let start = tmp.file_stem().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{start}.{}{ending}.tmp", &stem[..kept]))
}
/// The name inside one of those.
pub fn carried(name: &str) -> Option<&str> {
    let (made_by, name) = name.strip_prefix(OURS)?.strip_suffix(".tmp")?.split_once('.')?;
    let is_number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    made_by.split_once('-').filter(|(a, b)| is_number(a) && is_number(b) && !name.is_empty()).map(|_| name)
}
/// Removes copies that were never finished, because the computer or BridgeCraft stopped in the
/// middle. The photo itself is there under its own name, and the copy could go along unseen when
/// the folder is shared. A file that waits for its new name says so in its own, and is left alone.
#[cfg(not(target_arch = "wasm32"))]
pub fn sweep(folder: &Path) { sweep_older(folder, Duration::from_secs(24 * 60 * 60)) }
/// A page leaves none.
#[cfg(target_arch = "wasm32")]
pub fn sweep(_: &Path) {}
#[cfg(not(target_arch = "wasm32"))]
fn sweep_older(folder: &Path, than: Duration) {
    for p in fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()) {
        let is_copy = p.file_name().and_then(|n| n.to_str()?.strip_prefix(OURS)?.strip_suffix(".tmp")?.split_once('-'))
            .is_some_and(|(a, b)| [a, b].iter().all(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit())));
        if is_copy && fs::symlink_metadata(&p).is_ok_and(|m| m.is_file() && attributes::is_ours(&m) && attributes::touched(&m).is_some_and(|t| t.elapsed().is_ok_and(|age| age >= than))) { let _ = fs::remove_file(&p); }
    }
}
/// Whether a name is one of those.
pub fn is_temporary(name: &str) -> bool { name.starts_with(OURS) && name.ends_with(".tmp") }

/// This name in the folder, with a number after it if it is taken.
pub fn free_name(folder: &Path, name: &OsStr) -> PathBuf {
    let name = name.to_string_lossy();
    (1..).map(|n| folder.join(with_number(&name, n))).find(|p| !is_taken(p)).unwrap_or_default()
}
/// The same name with a number after it. The first one has none.
pub fn with_number(name: &str, n: usize) -> String {
    if n == 1 { return name.into() }
    let p = Path::new(name);
    let ending = p.extension().map_or(String::new(), |e| format!(".{}", e.to_string_lossy()));
    format!("{} {n}{ending}", p.file_stem().unwrap_or_default().to_string_lossy())
}

/// What a message calls a file. The whole path would push the reason out of sight.
pub fn name_of(path: &Path) -> String { shown(&path.file_name().map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy())) }
/// A name or path on one line of modest length, without characters that can't be seen.
/// It loses its middle, as the end of a name often tells files apart.
pub fn shown(name: &str) -> String {
    const HALF: usize = 32;
    let all: Vec<char> = name.chars().filter(|c| !unseen(*c)).collect();
    if all.len() <= 2 * HALF { return all.into_iter().collect() }
    all[..HALF].iter().chain(&['…']).chain(&all[all.len() - HALF + 1..]).collect()
}

pub fn remove_if_there(file: &Path) -> io::Result<()> {
    fs::remove_file(file).or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

/// Keeps a yes or no: an empty file that is there or not. Makes its folder if need be.
pub fn remember(file: &Path, yes: bool) -> io::Result<()> {
    if !yes { return remove_if_there(file) }
    if let Some(d) = file.parent() { fs::create_dir_all(d)? }
    replace(file, b"")
}

/// Looks a second time if the first one fails. On Windows a file has no name for a moment
/// while another program saves it, and then it only seems to be gone.
pub fn twice<T, E>(mut look: impl FnMut() -> Result<T, E>) -> Result<T, E> {
    const MOMENT: Duration = Duration::from_millis(5);
    look().or_else(|_| { background::pause(MOMENT); look() })
}

/// Whether something has this name, if only a link that leads nowhere.
pub fn is_taken(path: &Path) -> bool { fs::symlink_metadata(path).is_ok() }

/// Gives a file a new name and never replaces anything.
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    match attributes::rename_new(from, to) {
        Err(e) if e.kind() == io::ErrorKind::Unsupported => rename_carefully(from, to),
        done => done,
    }
}

/// For disks that can't refuse to replace, such as a camera's. A second name for
/// a file never replaces anything either. Where there are no second names, or for
/// a link, all we can do is look right before.
fn rename_carefully(from: &Path, to: &Path) -> io::Result<()> {
    if is_taken(to) { return Err(io::ErrorKind::AlreadyExists.into()) }
    if fs::symlink_metadata(from)?.is_file() {
        match fs::hard_link(from, to) {
            Ok(()) => return fs::remove_file(from).inspect_err(|_| { let _ = fs::remove_file(to); }),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(e),
            Err(_) => {}
        }
    }
    fs::rename(from, to)
}

pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> { save(path, bytes, false, attributes::swap) }

/// The same, for a file that other users of this computer shouldn't read.
pub fn replace_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if fs::is_file(path) { attributes::close_to_others(path) }
    save(path, bytes, true, attributes::swap)
}

/// Writes `bytes` to a file at `path` that must not be there yet, so that only
/// this user can read it. The bytes go into a temporary file beside it first,
/// and the move is made with [`rename_new`], which never replaces anything: if
/// something already has that name the answer is `AlreadyExists` and what is
/// there is untouched (the caller can take the next name). The temporary file
/// is removed on any failure.
pub fn save_new_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = temp_beside(path);
    let result = write_new(&tmp, bytes, path, None, true).and_then(|()| rename_new(&tmp, path));
    if result.is_err() { let _ = fs::remove_file(&tmp); }
    result
}

/// Replaces a file only if it is still as it was when it was read, so what
/// another app saved in between isn't lost. `None` means there was no file.
pub fn replace_unchanged(path: &Path, bytes: &[u8], was: Option<Stamp>) -> io::Result<()> {
    let changed = || io::Error::new(io::ErrorKind::ResourceBusy, t("another app just changed this file"));
    save(path, bytes, false, |tmp, target| {
        if was.is_none() {
            return rename_new(tmp, target).map_err(|e| if e.kind() == io::ErrorKind::AlreadyExists { changed() } else { e });
        }
        // Other copies of BridgeCraft wait their turn between the check and the swap.
        let _turn = attributes::hold(target)?;
        if stamp(target) != was { return Err(changed()) }
        attributes::swap(tmp, target)
    })
}

/// Writes the new file beside the old one, then `finish` puts it in place.
fn save(path: &Path, bytes: &[u8], private: bool, finish: impl FnOnce(&Path, &Path) -> io::Result<()>) -> io::Result<()> {
    if fs::is_symlink(path) && !fs::there_is(path) {
        return Err(io::Error::new(io::ErrorKind::NotFound, t("it is a link, and what it leads to isn't there")));
    }
    // Follow symlinks, so the link survives and its target is updated.
    let target = if fs::there_is(path) { fs::canonicalize(path)? } else { path.to_path_buf() };
    if files::is_online_only(&target) { return Err(io::Error::other(files::online_only())) }
    let old = fs::metadata(&target).ok();
    if old.as_ref().is_some_and(|m| m.permissions().readonly()) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, t("the file is locked")));
    }
    let tmp = temp_beside(&target);
    let result = write_new(&tmp, bytes, &target, old.as_ref(), private).and_then(|_| finish(&tmp, &target));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Copies a small file, attributes and all, to a name that must be free.
pub fn copy_new(from: &Path, to: &Path) -> io::Result<()> {
    let result = files::read(from, files::LARGEST).and_then(|b| write_new(to, &b, from, fs::metadata(from).ok().as_ref(), false));
    if result.as_ref().is_err_and(|e| e.kind() != io::ErrorKind::AlreadyExists) { let _ = fs::remove_file(to); }
    result
}

/// The whole new file, on the disk for good, and otherwise like the `old` one.
fn write_new(tmp: &Path, bytes: &[u8], target: &Path, old: Option<&fs::Metadata>, private: bool) -> io::Result<()> {
    let mut how = OpenOptions::new();
    how.write(true).create_new(true);
    match old { Some(m) => attributes::as_private(&mut how, m), None if private => attributes::for_us_only(&mut how), None => {} }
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

/// Characters that can't be seen, or that change the order of the text around them.
pub fn unseen(c: char) -> bool {
    c.is_control() || matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}'
        | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
        | '\u{feff}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_copies_that_were_never_finished_are_swept() {
        let d = tempfile::tempdir().unwrap();
        let long = temp_carrying(&d.path().join(format!("a.{}", "x".repeat(220))));
        let stay = [d.path().join("a.jpg"), temp_carrying(&d.path().join("a.jpg")), d.path().join(".bridgecraft-1-2.old.tmp"), d.path().join(".bridgecraft-x-2.tmp"), d.path().join(long.file_name().unwrap())];
        let copy = temp_beside(&stay[0]);
        for p in stay.iter().chain([&copy]) { std::fs::write(p, "photo").unwrap() }
        // A copy that is being made can carry the old date of its photo.
        File::options().write(true).open(&copy).unwrap().set_modified(std::time::SystemTime::UNIX_EPOCH).unwrap();
        sweep(d.path());
        assert!(copy.exists(), "it may still be written to");
        sweep_older(d.path(), Duration::ZERO);
        assert!(!copy.exists() && stay.iter().all(|p| p.exists()));
    }

    #[test]
    fn a_name_in_a_message_leaves_room_for_the_rest() {
        assert_eq!(name_of(Path::new("/a/IMG 1.jpg")), "IMG 1.jpg");
        assert_eq!(name_of(Path::new("a\nb\u{202e}gpj.exe")), "abgpj.exe");
        let long = name_of(Path::new(&format!("{}_0042.jpg", "é".repeat(240))));
        assert!(long.chars().count() == 64 && long.ends_with("_0042.jpg"), "{long}");
    }
    #[test]
    fn a_file_that_is_gone_for_a_moment_is_found() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a");
        let mut looks = 0;
        let mut look = || { looks += 1; if looks == 2 { fs::write(&p, "back").unwrap() } fs::read_to_string(&p) };
        assert_eq!(twice(&mut look).unwrap(), "back");
        assert!(twice(|| fs::read(d.path().join("none"))).is_err());
        assert_eq!(looks, 2);
    }
    #[test]
    fn a_new_private_file_never_replaces_one_that_is_there() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("shard.bin");
        save_new_private(&p, b"first").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"first");
        // The name is taken: refused, the old bytes stay, and no temporary is left beside it.
        assert_eq!(save_new_private(&p, b"second").unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&p).unwrap(), b"first");
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
        // Another free name works.
        let q = d.path().join("shaRd2.bin");
        save_new_private(&q, b"second").unwrap();
        assert_eq!(fs::read(&q).unwrap(), b"second");
    }

    #[test]
    fn a_rename_never_replaces_what_is_there() {
        for rename in [rename_new, rename_carefully] {
            let keep = tempfile::tempdir().unwrap();
            let d = keep.path();
            let (a, b) = (d.join("a"), d.join("b"));
            fs::write(&a, "a").unwrap();
            fs::write(&b, "b").unwrap();
            fs::create_dir(d.join("folder")).unwrap();
            #[allow(unused_mut)]
            let mut taken = vec![b.clone(), d.join("folder")];
            #[cfg(unix)]
            for (to, link) in [("gone", "broken"), ("b", "link")] {
                std::os::unix::fs::symlink(d.join(to), d.join(link)).unwrap();
                taken.push(d.join(link));
            }
            for t in &taken { assert_eq!(rename(&a, t).unwrap_err().kind(), io::ErrorKind::AlreadyExists, "{}", t.display()) }
            assert_eq!((fs::read(&a).unwrap(), fs::read(&b).unwrap()), (b"a".to_vec(), b"b".to_vec()));
            assert!(taken.iter().all(|t| is_taken(t)));
            rename(&a, &d.join("free é")).unwrap();
            assert!(!is_taken(&a) && fs::read(d.join("free é")).unwrap() == b"a");
            assert_eq!(rename(&a, &d.join("new")).unwrap_err().kind(), io::ErrorKind::NotFound);
            // A link itself is renamed, not what it leads to.
            #[cfg(unix)]
            { assert!(rename(&d.join("broken"), &b).is_err() && fs::read(&b).unwrap() == b"b");
              rename(&d.join("broken"), &d.join("still broken")).unwrap(); assert!(d.join("still broken").is_symlink()) }
        }
    }
}
