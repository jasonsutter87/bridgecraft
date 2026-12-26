//! Which files an assistant may touch. Every path from outside, and every path
//! read back from the library or a folder, goes through here before use.
use bridgecraft_core::entry::is_hidden;
use bridgecraft_core::fsutil;
use bridgecraft_core::meta::sidecar;
use std::fs;
use std::path::{Component, Path, PathBuf};

pub const OUTSIDE: &str = "not in an allowed folder, or not there";
const NONE_ALLOWED: &str = "No folders are allowed, so no files can be used. The person can allow one by adding \"--folder\" and its full path to this server's arguments.";

pub struct Folders {
    /// With links, short names and case resolved.
    allowed: Vec<PathBuf>,
    /// BridgeCraft's own files are off limits, wherever they are.
    private: PathBuf,
}

impl Folders {
    pub fn new(named: &[PathBuf], any_path: bool, home: &Path, private: PathBuf) -> Result<Folders, String> {
        let home = resolve(home);
        let mut allowed = vec![];
        for dir in named {
            let says = |what: &str| format!("--folder {}: {what}", dir.display());
            let real = dir.to_str().filter(|s| is_plain(s)).and_then(|_| resolve(dir)).ok_or_else(|| says("needs the full path of a folder on this computer"))?;
            if !real.is_dir() { return Err(says("is not a folder")) }
            let too_wide = real.parent().is_none() || within(Path::new(MAC_DISK), &real) || home.as_ref().is_some_and(|h| within(h, &real) || leads_to(&real, h));
            if too_wide && !any_path { return Err(says("is too wide. Name a folder inside it, or add --any-path if you really mean all of it")) }
            if within(&real, &private) { return Err(says("holds BridgeCraft's own files")) }
            allowed.push(real);
        }
        allowed.sort();
        allowed.dedup();
        Ok(Folders { allowed, private })
    }

    pub fn list(&self) -> &[PathBuf] { &self.allowed }

    /// The path to use for something that is there and allowed. Links on the way
    /// are followed first. A link at the end stays a link, so it is what gets
    /// renamed or trashed, but what it points at must be allowed too.
    pub fn find(&self, asked: &Path) -> Result<PathBuf, String> {
        if self.allowed.is_empty() { return Err(NONE_ALLOWED.into()) }
        if !asked.to_str().is_some_and(is_plain) { return Err("needs a full path on this computer, without \"..\"".into()) }
        self.check(asked).ok_or_else(|| OUTSIDE.into())
    }

    pub fn folder(&self, asked: &Path) -> Result<PathBuf, String> {
        let p = self.find(asked)?;
        if p.is_dir() { Ok(p) } else { Err("is not a folder".into()) }
    }

    /// A file whose tags may be used as well: they can be in a second file.
    pub fn file(&self, asked: &Path) -> Result<PathBuf, String> { fsutil::twice(|| self.file_now(asked)) }

    fn file_now(&self, asked: &Path) -> Result<PathBuf, String> {
        let p = self.find(asked)?;
        if !p.is_file() { return Err("is not a file".into()) }
        self.sidecar_is_ours(&p)?;
        Ok(p)
    }

    /// Checks a path we already have, just before it is used. It must still lead
    /// to the same place.
    pub fn again(&self, path: &Path) -> Result<(), String> {
        let now = self.file(path)?;
        if now == path { Ok(()) } else { Err(OUTSIDE.into()) }
    }

    /// Reads something that was allowed when it was found. None if it leads elsewhere
    /// before or after that, as when a link took its place meanwhile.
    pub fn reading<T>(&self, path: &Path, read: impl FnOnce(&Path) -> T) -> Option<T> {
        if !self.allows(path) { return None }
        let found = read(path);
        self.allows(path).then_some(found)
    }

    /// For files met in a folder or a collection, which aren't errors when left out.
    pub fn allows(&self, path: &Path) -> bool {
        self.find(path).is_ok_and(|p| p.is_dir() || self.sidecar_is_ours(&p).is_ok())
    }

    fn sidecar_is_ours(&self, file: &Path) -> Result<(), String> {
        let side = sidecar(file);
        if fs::symlink_metadata(&side).is_ok() && self.check(&side).is_none() { return Err("has its tags outside the allowed folders".into()) }
        Ok(())
    }

    fn check(&self, path: &Path) -> Option<PathBuf> {
        let real = resolve(path)?;
        if !self.holds(&real) { return None }
        if !fs::symlink_metadata(path).ok()?.is_symlink() { return Some(real) }
        let link = resolve(path.parent()?)?.join(path.file_name()?);
        self.holds(&link).then_some(link)
    }

    /// For a path with nothing left to resolve but perhaps a link at its end.
    fn holds(&self, real: &Path) -> bool {
        self.allowed.iter().any(|a| real.strip_prefix(a).is_ok_and(|rest| !has_hidden(a, rest))) && !within(real, &self.private)
    }
}

/// Text that can only mean a place on this computer. This comes before the disk
/// is asked: on Windows, merely looking at a network path signs in to it.
fn is_plain(asked: &str) -> bool {
    let p = Path::new(asked);
    p.is_absolute() && !asked.contains('\0') && !p.components().any(|c| c == Component::ParentDir) && (!cfg!(windows) || is_drive_path(asked))
}

/// `C:\...` and nothing else: no `\\server`, no `\\?\` or `\\.\` devices, and
/// no second colon, which would name a hidden stream inside a file.
fn is_drive_path(asked: &str) -> bool {
    let b = asked.as_bytes();
    b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/') && !asked[2..].contains(':')
}

/// Follows links and turns short names and other spellings into the real one.
fn resolve(path: &Path) -> Option<PathBuf> {
    let real = fs::canonicalize(path).ok()?;
    if !cfg!(windows) { return Some(real) }
    // Windows answers `\\?\C:\...`. The library and other apps use the plain form.
    let plain = real.to_str()?.strip_prefix(r"\\?\").filter(|p| is_drive_path(p)).map(PathBuf::from)?;
    if is_passing(path, &plain) { return None }
    (fs::canonicalize(&plain).ok()? == real).then_some(plain)
}

/// Whether this is the name that Windows gives a file for a moment while another one takes its
/// place: `a.jpg~RF1b2c.TMP`. It is gone right after, so whoever asked has to look again.
fn is_passing(asked: &Path, real: &Path) -> bool {
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let real = name(real);
    let number = real.strip_suffix(".tmp").and_then(|n| n.rsplit_once("~rf")).map(|(_, n)| n);
    name(asked) != real && number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn has_hidden(root: &Path, rest: &Path) -> bool {
    let mut at = root.to_path_buf();
    rest.components().any(|c| {
        at.push(c);
        is_hidden(&at)
    })
}

/// True if `path` is `dir` or inside it, however either is spelled.
fn within(path: &Path, dir: &Path) -> bool {
    let Some(dir) = resolve(dir) else { return false };
    path.ancestors().any(|a| same(a, &dir))
}

/// Where a Mac keeps every user's files. `/Users` only looks as if it were elsewhere.
const MAC_DISK: &str = "/System/Volumes/Data";

/// A disk or folder can appear in a second place, which isn't among those that hold
/// home. This looks there for each last part of home's path.
fn leads_to(dir: &Path, home: &Path) -> bool {
    home.ancestors().any(|a| home.strip_prefix(a).is_ok_and(|rest| same(&dir.join(rest), home)))
}

#[cfg(unix)]
fn same(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let id = |p: &Path| fs::metadata(p).ok().map(|m| (m.dev(), m.ino()));
    a == b || id(a).is_some_and(|x| id(b) == Some(x))
}
#[cfg(not(unix))]
fn same(a: &Path, b: &Path) -> bool { a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase() }

#[cfg(test)]
mod tests {
    use super::*;

    struct Place { _keep: tempfile::TempDir, root: PathBuf, allowed: PathBuf }

    /// `in/a.jpg` is allowed. `out/b.jpg` and `in/config` are not.
    fn place() -> (Place, Folders) {
        let keep = tempfile::tempdir().unwrap();
        let root = resolve(keep.path()).unwrap();
        let allowed = root.join("in");
        for d in ["in/sub", "in/config", "in/.git", "out"] { fs::create_dir_all(root.join(d)).unwrap() }
        for f in ["in/a.jpg", "in/sub/c.jpg", "in/config/library.json", "in/.git/d.jpg", "in/.e.jpg", "out/b.jpg", "in-too.jpg"] { fs::write(root.join(f), f).unwrap() }
        let folders = Folders::new(std::slice::from_ref(&allowed), false, &root.join("out"), allowed.join("config")).unwrap();
        (Place { _keep: keep, root, allowed }, folders)
    }
    
    #[test]
    fn a_name_that_windows_gives_for_a_moment_is_not_taken_for_the_file() {
        let is = |asked: &str, real: &str| is_passing(Path::new(asked), Path::new(real));
        assert!(is("8.jpg", "8.jpg~RF8dfe9.TMP"));
        // Someone's own file with such a name is what they asked for.
        assert!(!is("8.jpg~RF8dfe9.TMP", "8.jpg~RF8dfe9.TMP") && !is("8.JPG~rf8dfe9.tmp", "8.jpg~RF8dfe9.TMP"));
        for other in ["8.jpg", "8.tmp", "8.jpg~RF.TMP", "8.jpg~RFxyz.TMP", "8.jpg~RF8dfe9.jpg"] { assert!(!is("short~1.jpg", other), "{other}") }
    }

    #[test]
    fn only_what_is_inside_is_found() {
        let (p, f) = place();
        assert_eq!(f.file(&p.allowed.join("a.jpg")).unwrap(), p.allowed.join("a.jpg"));
        assert!(f.folder(&p.allowed).is_ok());
        for no in ["out/b.jpg", "in/../out/b.jpg", "in/sub/../a.jpg", "in/.git/d.jpg", "in/.e.jpg", "in/config/library.json", "in/config", "in-too.jpg", "in/none.jpg", "."] {
            assert!(f.find(&p.root.join(no)).is_err(), "{no}");
        }
        for no in ["", "a.jpg", "./a.jpg", "~/a.jpg", "/", "\0"] { assert!(f.find(no.as_ref()).is_err(), "{no:?}") }
        let gone = f.find(&p.root.join("out/none")).unwrap_err();
        assert_eq!(gone, f.find(&p.root.join("out/b.jpg")).unwrap_err(), "refusals don't say what exists");
    }

    #[test]
    fn another_spelling_leads_nowhere_new() {
        let (p, f) = place();
        let up = |s: &str| p.root.join(s);
        for no in ["IN/CONFIG/library.json", "in/Config/Library.json", "OUT/b.jpg"] { assert!(f.find(&up(no)).is_err(), "{no}") }
        // Where case doesn't matter, the answer is inside. Elsewhere there is no such file.
        if let Ok(found) = f.find(&up("in/A.JPG")) { assert!(found.starts_with(&p.allowed)) }
    }

    #[cfg(unix)]
    #[test]
    fn links_are_judged_by_where_they_lead() {
        use std::os::unix::fs::symlink;
        let (p, f) = place();
        let at = |s: &str| p.allowed.join(s);
        symlink(p.root.join("out/b.jpg"), at("out.jpg")).unwrap();
        symlink(p.root.join("out"), at("door")).unwrap();
        symlink(at("config"), at("innocent")).unwrap();
        symlink(at("a.jpg"), at("fine.jpg")).unwrap();
        symlink(&p.allowed, p.root.join("out/way-in")).unwrap();
        for no in ["out.jpg", "door", "door/b.jpg", "innocent", "innocent/library.json"] { assert!(f.find(&at(no)).is_err(), "{no}"); assert!(!f.allows(&at(no))) }
        assert_eq!(f.file(&at("fine.jpg")).unwrap(), at("fine.jpg"), "the link itself, not its target");
        assert_eq!(f.file(&p.root.join("out/way-in/a.jpg")).unwrap(), at("a.jpg"));
        // Tags kept outside are not ours to read or replace.
        fs::write(p.root.join("out/s.xmp"), "").unwrap();
        fs::write(at("r.cr3"), "").unwrap();
        assert!(f.file(&at("r.cr3")).is_ok());
        symlink(p.root.join("out/s.xmp"), at("r.xmp")).unwrap();
        assert!(f.file(&at("r.cr3")).unwrap_err().contains("tags"));
        assert!(!f.allows(&at("r.cr3")));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_swapped_for_a_link_is_noticed() {
        let (p, f) = place();
        let file = f.file(&p.allowed.join("sub/c.jpg")).unwrap();
        assert!(f.again(&file).is_ok());
        fs::rename(p.allowed.join("sub"), p.allowed.join("old")).unwrap();
        fs::write(p.root.join("out/c.jpg"), "").unwrap();
        std::os::unix::fs::symlink(p.root.join("out"), p.allowed.join("sub")).unwrap();
        assert!(f.again(&file).is_err());
        fs::remove_file(p.allowed.join("sub")).unwrap();
        std::os::unix::fs::symlink(p.allowed.join("old"), p.allowed.join("sub")).unwrap();
        assert!(f.again(&file).is_err(), "allowed, but not the file that was checked");
    }

    #[cfg(unix)]
    #[test]
    fn what_was_read_through_a_new_link_is_not_used() {
        let (p, f) = place();
        let (file, side) = (p.allowed.join("a.jpg"), p.allowed.join("a.jpg.xmp"));
        let swap = |to: &str| { let _ = fs::remove_file(&file); std::os::unix::fs::symlink(p.root.join(to), &file).unwrap() };
        assert_eq!(f.reading(&file, |p| fs::read_to_string(p).unwrap()).unwrap(), "in/a.jpg");
        assert!(f.reading(&file, |p| { swap("out/b.jpg"); fs::read_to_string(p).unwrap() }).is_none(), "put there meanwhile");
        assert!(f.reading::<()>(&file, |_| panic!("read")).is_none(), "there before");
        swap("in/sub/c.jpg");
        assert!(f.reading(&file, |_| ()).is_some(), "still allowed");
        assert!(f.reading(&file, |_| std::os::unix::fs::symlink(p.root.join("out/b.jpg"), &side).unwrap()).is_none(), "nor its tags");
    }

    /// A Mac has a second way to the same folders, which isn't a link.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_home_folder_by_another_way_is_still_too_wide() {
        let (p, _) = place();
        let other = Path::new("/System/Volumes/Data").join(p.allowed.strip_prefix("/").unwrap());
        assert!(other.is_dir());
        let e = Folders::new(&[other], false, &p.allowed.join("sub"), p.root.join("none")).err().unwrap();
        assert!(e.contains("too wide"), "{e}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_whole_disk_is_too_wide_wherever_home_is() {
        let (p, _) = place();
        for wide in ["/System/Volumes/Data", "/System/Volumes/data/", "/System/Volumes", "/System", "/.nofollow", "/.nofollow/", "/.nofollow/private"] {
            let new = |any| Folders::new(&[wide.into()], any, &p.allowed.join("sub"), p.allowed.join("config"));
            assert!(new(false).err().is_some_and(|e| e.contains("too wide")), "{wide}");
        }
    }

    #[test]
    fn only_drive_paths_are_plain_on_windows() {
        for yes in [r"C:\a", "c:/a b/ü.jpg"] { assert!(is_drive_path(yes), "{yes}") }
        for no in ["", "C:", "C:a", r"\a", r"\\server\share\a", "//server/share", r"\\?\C:\a", r"\\.\C:\a", r"\\?\UNC\s\a", r"C:\a.jpg:hidden", "/c/a"] { assert!(!is_drive_path(no), "{no}") }
    }

    #[test]
    fn wide_and_wrong_folders_are_refused_at_the_start() {
        let (p, _) = place();
        let new = |d: &Path, any| Folders::new(&[d.to_path_buf()], any, &p.allowed.join("sub"), p.allowed.join("config"));
        let top = p.root.ancestors().last().unwrap().to_path_buf();
        for wide in [&top, &p.root, &p.allowed, &p.allowed.join("sub")] {
            assert!(new(wide, false).err().unwrap().contains("too wide"), "{}", wide.display());
            assert!(new(wide, true).is_ok(), "{}", wide.display());
        }
        for bad in [p.root.join("none"), p.root.join("out/b.jpg"), "out".into(), p.allowed.join("config")] { assert!(new(&bad, true).is_err(), "{}", bad.display()) }
        assert!(Folders::new(&[], false, &p.root, p.root.clone()).unwrap().find(&p.allowed).unwrap_err().contains("--folder"));
    }
}
